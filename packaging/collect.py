#!/usr/bin/env python3
"""Collect matching-source candidate artifacts and checksums; never publish them."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--artifacts", type=Path, action="append", required=True)
    parser.add_argument("--flatpak", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    manifest = args.source / "source-manifest.json"
    source_hash = sha(manifest)
    version = json.loads(manifest.read_text())["version"]
    inputs = [manifest]
    targets = set()
    for directory in args.artifacts:
        records = list(directory.glob("build-*.json"))
        assert len(records) == 1, "Each target needs one completed build record"
        record = records[0]
        data = json.loads(record.read_text())
        assert data["source_manifest_sha256"] == source_hash and data["version"] == version, "Do not mix native artifacts from different source snapshots"
        targets.add(data["target"])
        artifacts = [*directory.glob("*.deb"), *[path for path in directory.glob("*.rpm") if "0.transaction" not in path.name], *directory.glob("*-source.tar.gz"), *(directory / "tarball").glob("*.tar.gz*")]
        assert artifacts, "A build record without its artifacts is incomplete"
        for path in artifacts:
            assert data["artifacts"].get(str(path.relative_to(directory))) == sha(path), f"Artifact changed after build: {path.name}"
        inputs += [record, *artifacts]
    assert targets == {"debian13", "ubuntu2604", "fedora44"}, "The candidate needs all three agreed native targets"
    if args.flatpak:
        record = args.flatpak / "build-flatpak.json"
        data = json.loads(record.read_text())
        assert data["source_manifest_sha256"] == source_hash, "Flatpak prototype must match the release source snapshot"
        bundles = list(args.flatpak.glob("*.flatpak"))
        assert len(bundles) == 1 and sha(bundles[0]) == data["sha256"], "Flatpak bundle changed after build"
        inputs += [record, *bundles]
    args.output.mkdir(parents=True, exist_ok=False)
    for path in inputs:
        dest = args.output / path.name
        assert not dest.exists(), f"Duplicate candidate filename: {path.name}"
        shutil.copy2(path, dest)
    lines = [f"{sha(path)}  {path.name}" for path in sorted(args.output.iterdir()) if path.is_file()]
    (args.output / "SHA256SUMS").write_text("\n".join(lines) + "\n")
    print(args.output.resolve())
