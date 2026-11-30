#!/usr/bin/env python3
"""Create immutable vendored source inputs, then build native packages in clean containers."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]
TARGETS = {"debian13": ("debian:13", "deb"), "ubuntu2604": ("ubuntu:26.04", "deb"), "fedora44": ("fedora:44", "rpm")}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def verify_source(source):
    manifest = json.loads((source / "source-manifest.json").read_text())
    for name, expected in manifest["files"].items():
        path = source / name
        if not path.is_file() or digest(path) != expected:
            raise ValueError("Source changed after capture: " + name)
    return manifest


def snapshot(destination):
    if destination.exists():
        raise FileExistsError("Choose a fresh source snapshot directory")
    paths = [ROOT / name for name in ["Cargo.toml", "Cargo.lock", "LICENSE", "README.md", "CHANGELOG.md", "install.sh"]]
    for directory in ["src", "data", "packaging", "tests"]:
        paths.extend(path for path in (ROOT / directory).rglob("*") if path.is_file() and "__pycache__" not in path.parts and path.suffix != ".pyc")
    before = {str(path.relative_to(ROOT)): digest(path) for path in sorted(paths)}
    destination.mkdir(parents=True)
    for path in paths:
        copied = destination / path.relative_to(ROOT)
        copied.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(path, copied)
    if before != {str(path.relative_to(ROOT)): digest(path) for path in paths} or before != {name: digest(destination / name) for name in before}:
        raise RuntimeError("Source changed during capture; keep this failed snapshot for inspection and retry in a new directory")
    cargo = Path.home() / ".cargo/bin/cargo"
    result = subprocess.run([str(cargo), "vendor", "--offline", "--locked", str(destination / "vendor")], cwd=destination, text=True, capture_output=True)
    if result.returncode:
        raise RuntimeError(result.stderr)
    (destination / ".cargo").mkdir()
    (destination / ".cargo/config.toml").write_text('[source.crates-io]\nreplace-with = "vendored-sources"\n[source.vendored-sources]\ndirectory = "vendor"\n')
    manifest = {"version": tomllib.loads((destination / "Cargo.toml").read_text())["package"]["version"], "toolchain": "1.99.0", "source_date_epoch": int((destination / "Cargo.toml").stat().st_mtime), "files": before}
    (destination / "source-manifest.json").write_text(json.dumps(manifest, sort_keys=True, indent=2) + "\n")
    print(destination)


def build(target, source, output, tools):
    source = source.resolve(strict=True)
    verify_source(source)
    if output.exists() and any(output.iterdir()):
        raise FileExistsError("Use a fresh artifact directory so stale outputs cannot mix with a new build")
    output.mkdir(parents=True, exist_ok=True)
    base, family = TARGETS[target]
    image = f"filescope-builder-{target}:local"
    if tools:
        subprocess.run(["docker", "build", "--platform", "linux/amd64", "-f", str(ROOT / "packaging/Dockerfile.native"), "--build-arg", f"BASE={base}", "--build-arg", f"FAMILY={family}", "-t", image, str(ROOT / "packaging")], check=True)
    subprocess.run(["docker", "run", "--rm", "--platform", "linux/amd64", "--network=none",
                    "--mount", f"type=bind,src={source},dst=/source,readonly",
                    "--mount", f"type=bind,src={output.resolve()},dst=/output",
                    "--mount", f"type=volume,src=filescope-cargo-{target}-1-99,dst=/cache",
                    "--env", "CARGO_TARGET_DIR=/cache/target", image,
                    "python3", "/source/packaging/in-container.py", target, str(os.getuid()), str(os.getgid())], check=True)
    record_file = output / f"build-{target}.json"
    record = json.loads(record_file.read_text())
    record["tooling_image_id"] = subprocess.check_output(["docker", "image", "inspect", image, "--format", "{{.Id}}"], text=True).strip()
    record["base_image_digests"] = json.loads(subprocess.check_output(["docker", "image", "inspect", base, "--format", "{{json .RepoDigests}}"], text=True))
    record_file.write_text(json.dumps(record, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    capture = commands.add_parser("snapshot")
    capture.add_argument("destination", type=Path)
    native = commands.add_parser("build")
    native.add_argument("target", choices=TARGETS)
    native.add_argument("--source", type=Path, required=True)
    native.add_argument("--output", type=Path, required=True)
    native.add_argument("--tools", action="store_true", help="build the pinned native tooling image first")
    args = parser.parse_args()
    if args.command == "snapshot":
        snapshot(args.destination.resolve())
    else:
        build(args.target, args.source, args.output, args.tools)
