#!/usr/bin/env python3
"""Local feasibility builder; requires a private GNOME50 SDK/Rust installation."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "packaging"))
from native import verify_source

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--installation", type=Path, required=True)
    parser.add_argument("--builder", type=Path, default=Path("flatpak-builder"))
    parser.add_argument("--vte", type=Path, required=True)
    args = parser.parse_args()
    source = args.source.resolve(strict=True)
    source_manifest = verify_source(source)
    manifest = json.loads((source / "packaging/flatpak/dev.filescope.Filescope.json").read_text())
    args.work.mkdir(parents=True, exist_ok=True)
    context = args.work.resolve() / "context"
    context.mkdir(exist_ok=True)
    archive = args.vte.resolve(strict=True)
    assert hashlib.sha256(archive.read_bytes()).hexdigest() == manifest["modules"][0]["sources"][0]["sha256"]
    vte = manifest["modules"][0]["sources"][0]
    del vte["url"]
    vte["path"] = str(archive)
    manifest["modules"][1]["sources"][0]["path"] = str(source)
    manifest["build-options"]["env"]["SOURCE_DATE_EPOCH"] = str(source_manifest["source_date_epoch"])
    input_file = context / "dev.filescope.Filescope.json"
    input_file.write_text(json.dumps(manifest, indent=2) + "\n")
    env = {**os.environ, "FLATPAK_USER_DIR": str(args.installation.resolve(strict=True))}
    lock = json.loads((source / "packaging/flatpak/sdk-lock.json").read_text())
    for ref, expected in lock.items():
        actual = subprocess.check_output(["flatpak", "info", "--show-commit", ref], env=env, text=True).strip()
        assert actual == expected, f"SDK/runtime commit changed; prepare the pinned private installation: {ref}"
    if args.builder.is_file():
        env["PATH"] = str(args.builder.resolve().parent) + os.pathsep + env.get("PATH", "")
    command = [str(args.builder.resolve()) if args.builder.is_file() else str(args.builder), "--force-clean", "--jobs=2", "--disable-download", "--disable-rofiles-fuse", "--default-branch=candidate", "--arch=x86_64", "--repo=" + str(args.work.resolve() / "repo"), "--state-dir=" + str(args.work.resolve() / "state"), str(args.work.resolve() / "build"), str(input_file)]
    subprocess.run(command, check=True, env=env)
    bundle = args.work.resolve() / f"dev.filescope.Filescope-{source_manifest['version']}-feasibility-x86_64.flatpak"
    subprocess.run(["flatpak", "build-bundle", str(args.work.resolve() / "repo"), str(bundle), "dev.filescope.Filescope", "candidate"], check=True, env=env)
    commits = {ref: subprocess.check_output(["flatpak", "info", "--show-commit", ref], env=env, text=True).strip() for ref in ["org.gnome.Platform//50", "org.gnome.Sdk//50", "org.freedesktop.Sdk.Extension.rust-stable//25.08"]}
    record = {"version": source_manifest["version"], "source_manifest_sha256": hashlib.sha256((source / "source-manifest.json").read_bytes()).hexdigest(), "runtime": "org.gnome.Platform//50", "commits": commits, "status": "local feasibility; host integration and submission pending", "sha256": hashlib.sha256(bundle.read_bytes()).hexdigest()}
    (args.work / "build-flatpak.json").write_text(json.dumps(record, indent=2) + "\n")
    print(bundle)
