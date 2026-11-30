#!/usr/bin/env python3
"""Internal native builder; run only in packaging/native.py's disposable container."""
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tomllib

target, uid, gid = sys.argv[1:]
assert Path("/source/source-manifest.json").is_file() and Path("/output").is_dir()
manifest = json.loads(Path("/source/source-manifest.json").read_text())
version = manifest["version"]
os.environ["SOURCE_DATE_EPOCH"] = str(manifest["source_date_epoch"])
os.environ["CARGO_BUILD_JOBS"] = "2"
source = Path("/build") / f"filescope-{version}"
shutil.copytree("/source", source)
os.chdir(source)


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def output(*args):
    return subprocess.check_output(args, text=True).strip()


if target in ["debian13", "ubuntu2604"]:
    shutil.copytree(source / "packaging/debian", source / "debian")
    date = datetime.fromtimestamp(manifest["source_date_epoch"], timezone.utc).strftime("%a, %d %b %Y %H:%M:%S +0000")
    (source / "debian/changelog").write_text(f"filescope ({version}-1~{target}) unstable; urgency=medium\n\n  * Isolated candidate build for {target}.\n\n -- Filescope contributors <noreply@github.com>  {date}\n")
    # The pinned Rust toolchain is installed outside dpkg's package database.
    run("dpkg-buildpackage", "-b", "-us", "-uc", "-d")
    for package in Path("/build").glob("*.deb"):
        shutil.copy2(package, "/output/" + package.name)
else:
    top = Path("/build/rpmbuild")
    for directory in ["BUILD", "RPMS", "SOURCES", "SPECS", "SRPMS"]:
        (top / directory).mkdir(parents=True)
    archive = top / "SOURCES" / f"filescope-{version}.tar.gz"
    with tarfile.open(archive, "w:gz", compresslevel=1) as bundle:
        bundle.add(source, arcname=source.name)
    for release in ["0.transaction", "1"]:
        run("rpmbuild", "-bb", str(source / "packaging/rpm/filescope.spec"), "--define", f"filescope_version {version}", "--define", f"filescope_release {release}", "--define", f"_topdir {top}", "--define", "debug_package %{nil}")
    for package in (top / "RPMS").rglob("*.rpm"):
        shutil.copy2(package, "/output/" + package.name)

record = {"target": target, "version": version, "rustc": output("rustc", "--version"), "source_manifest_sha256": hashlib.sha256(Path("/source/source-manifest.json").read_bytes()).hexdigest(),
          "libraries": {name: output("pkg-config", "--modversion", name) for name in ["gtk4", "libadwaita-1", "vte-2.91-gtk4"]}}
if target == "debian13":
    tarball_env = {**os.environ, "FILESCOPE_DISTRIBUTION": "tarball"}
    run("cargo", "build", "--release", "--locked", "--offline", env=tarball_env)
    run("python3", "packaging/release.py", "--binary", os.environ["CARGO_TARGET_DIR"] + "/release/filescope", "--output", "/output/tarball")
    with tarfile.open(f"/output/filescope-{version}-source.tar.gz", "w:gz", compresslevel=1) as bundle:
        bundle.add("/source", arcname=f"filescope-{version}")
record["artifacts"] = {str(path.relative_to("/output")): hashlib.sha256(path.read_bytes()).hexdigest() for path in Path("/output").rglob("*") if path.is_file()}
Path(f"/output/build-{target}.json").write_text(json.dumps(record, indent=2) + "\n")
for path in Path("/output").rglob("*"):
    os.chown(path, int(uid), int(gid))
