#!/usr/bin/env python3
"""Verify a built candidate with the real package manager in a fresh target container."""
import argparse
import os
import shlex
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
TARGETS = {"debian13": ("debian:13", "deb"), "ubuntu2604": ("ubuntu:26.04", "deb"), "fedora44": ("fedora:44", "rpm")}

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=TARGETS)
    parser.add_argument("--artifacts", type=Path, required=True)
    parser.add_argument("--results", type=Path, required=True)
    parser.add_argument("--tarball", type=Path)
    args = parser.parse_args()
    base, family = TARGETS[args.target]
    artifacts = args.artifacts.resolve(strict=True)
    package = next(p for p in artifacts.glob("*." + ("deb" if family == "deb" else "rpm")) if "0.transaction" not in p.name)
    args.results.mkdir(parents=True, exist_ok=True)
    bootstrap = "apt-get update -qq && apt-get install -y --no-install-recommends python3 >/tmp/bootstrap.log" if family == "deb" else "printf '\\nkeepcache=True\\nmax_parallel_downloads=10\\nfastestmirror=True\\n' >> /etc/dnf/dnf.conf && dnf install -y --setopt=install_weak_deps=False python3 >/tmp/bootstrap.log"
    check_args = ["python3", "/check.py", family, "/artifacts/" + package.name, "--result", "/results/" + args.target + ".json"]
    mounts = []
    if family == "rpm":
        mounts += ["--mount", "type=volume,src=filescope-dnf-check-cache-44,dst=/var/cache/libdnf5"]
    if args.tarball:
        mounts += ["--mount", f"type=bind,src={args.tarball.resolve(strict=True)},dst=/candidate.tar.gz,readonly"]
        check_args += ["--tarball", "/candidate.tar.gz"]
    check = shlex.join(check_args)
    script = bootstrap + " && " + check + f" && chown -R {os.getuid()}:{os.getgid()} /results"
    subprocess.run(["docker", "run", "--rm", "--platform", "linux/amd64", "--env", "FILESCOPE_PACKAGE_TRANSACTION=1", "--env", "DEBIAN_FRONTEND=noninteractive",
                    "--mount", f"type=bind,src={artifacts},dst=/artifacts,readonly",
                    "--mount", f"type=bind,src={args.results.resolve()},dst=/results",
                    "--mount", f"type=bind,src={ROOT / 'tests/native_install.py'},dst=/check.py,readonly", *mounts, base, "sh", "-c", script], check=True)
