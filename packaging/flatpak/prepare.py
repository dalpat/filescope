#!/usr/bin/env python3
"""Prepare task-private Flatpak SDK/tooling; never install host packages or user apps."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]
VTE_SHA = "0414e31583836aeb7878da25f67c515f7e8879917ecc37c92e26b83e8d8fc3e3"


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--work", type=Path, required=True)
    args = parser.parse_args()
    work = args.work.resolve()
    work.mkdir(parents=True, exist_ok=True)
    installation = work / "installation"
    assert installation != Path.home() / ".local/share/flatpak"
    env = {**os.environ, "FLATPAK_USER_DIR": str(installation)}
    run("flatpak", "--user", "remote-add", "--if-not-exists", "flathub", "https://dl.flathub.org/repo/flathub.flatpakrepo", env=env)
    lock = json.loads((ROOT / "packaging/flatpak/sdk-lock.json").read_text())
    for ref, commit in lock.items():
        if ref.startswith("org.gnome.Platform"):
            system = subprocess.run(["flatpak", "--system", "info", "--show-commit", ref], text=True, capture_output=True)
            if system.returncode == 0 and system.stdout.strip() == commit:
                continue
        run("flatpak", "--user", "install", "-y", "--noninteractive", "--no-related", "--no-deps", "--arch=x86_64", "flathub", ref, env=env)
        actual = subprocess.check_output(["flatpak", "--user", "info", "--show-commit", ref], text=True, env=env).strip()
        if actual != commit:
            run("flatpak", "--user", "update", "-y", "--noninteractive", "--no-related", "--commit=" + commit, ref, env=env)
    tools = work / "tools"
    tools.mkdir(exist_ok=True)
    image = "filescope-builder-debian13:local"
    if subprocess.run(["docker", "image", "inspect", image], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode:
        run("docker", "build", "--platform", "linux/amd64", "-f", str(ROOT / "packaging/Dockerfile.native"), "--build-arg", "BASE=debian:13", "--build-arg", "FAMILY=deb", "-t", image, str(ROOT / "packaging"))
    script = 'apt-get update -qq && cd /tmp && apt-get download flatpak-builder appstream appstream-compose libappstream5 libappstream-compose0 && for p in *.deb; do dpkg-deb -x "$p" /tools; done'
    run("docker", "run", "--rm", "--mount", f"type=bind,src={tools},dst=/tools", image, "sh", "-c", script + f" && chown -R {os.getuid()}:{os.getgid()} /tools")
    cli = tools / "usr/bin/appstreamcli"
    cli.replace(cli.with_name("appstreamcli.real"))
    cli.write_text('''#!/bin/sh
set -eu
tool_prefix=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
export LD_LIBRARY_PATH="$tool_prefix/lib/x86_64-linux-gnu${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
if [ "${1:-}" = compose ]; then
    shift
    exec "$tool_prefix/libexec/appstreamcli-compose" "$@"
fi
exec "$tool_prefix/bin/appstreamcli.real" "$@"
''')
    cli.chmod(0o755)
    archive = work / "vte-0.84.0.tar.xz"
    if not archive.exists() or hashlib.sha256(archive.read_bytes()).hexdigest() != VTE_SHA:
        run("curl", "--fail", "--location", "--retry", "3", "--max-time", "300", "https://download.gnome.org/sources/vte/0.84/vte-0.84.0.tar.xz", "--output", str(archive))
    assert hashlib.sha256(archive.read_bytes()).hexdigest() == VTE_SHA
    print(json.dumps({"installation": str(installation), "builder": str(tools / "usr/bin/flatpak-builder"), "vte": str(archive)}, indent=2))
