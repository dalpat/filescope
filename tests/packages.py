#!/usr/bin/env python3
"""Shared staging/migration contracts; installed transaction checks run in containers."""
import json
import hashlib
from pathlib import Path
import subprocess
import tempfile
import tomllib
import unittest
import sys

REPO = Path(__file__).resolve().parents[1]
APP_ID = "dev.filescope.Filescope"
sys.path.insert(0, str(REPO / "packaging"))
import native


class Packages(unittest.TestCase):
    def test_native_build_rejects_modified_source_snapshot(self):
        with tempfile.TemporaryDirectory(prefix="filescope-source-integrity-") as directory:
            root = Path(directory)
            source = root / "source"
            source.mkdir()
            code = source / "main.rs"
            code.write_text("approved source")
            manifest = {"files": {"main.rs": native.digest(code)}}
            (source / "source-manifest.json").write_text(json.dumps(manifest))
            native.verify_source(source)
            code.write_text("source changed after capture")
            with self.assertRaisesRegex(ValueError, "Source changed"):
                native.verify_source(source)
    def test_collector_rejects_modified_artifact(self):
        with tempfile.TemporaryDirectory(prefix="filescope-candidate-integrity-") as directory:
            root = Path(directory)
            source = root / "source"
            source.mkdir()
            manifest = source / "source-manifest.json"
            manifest.write_text('{"version":"0.8.0"}\n')
            command = ["python3", str(REPO / "packaging/collect.py"), "--source", str(source), "--output", str(root / "release")]
            for target in ["debian13", "ubuntu2604", "fedora44"]:
                folder = root / target
                folder.mkdir()
                name = "filescope-" + target + (".rpm" if target == "fedora44" else ".deb")
                (folder / name).write_bytes(b"modified" if target == "debian13" else b"approved")
                record = {"target": target, "version": "0.8.0", "source_manifest_sha256": hashlib.sha256(manifest.read_bytes()).hexdigest(), "artifacts": {name: hashlib.sha256(b"approved").hexdigest()}}
                (folder / f"build-{target}.json").write_text(json.dumps(record))
                command += ["--artifacts", str(folder)]
            result = subprocess.run(command, text=True, capture_output=True)
            assert result.returncode != 0, "Modified native bytes reached the candidate directory"
            assert not (root / "release").exists()

    def test_native_package_installs_only_owned_system_files(self):
        version = tomllib.loads((REPO / "Cargo.toml").read_text())["package"]["version"]
        with tempfile.TemporaryDirectory(prefix="filescope-package-stage-") as directory:
            root = Path(directory)
            binary = root / "binary"
            binary.write_text(f"#!/bin/sh\nprintf 'filescope-update-v1\\n{version}\\nx86_64\\n'\n")
            binary.chmod(0o755)
            for channel, owner in [("deb", "apt"), ("rpm", "dnf"), ("flatpak", "flatpak")]:
                dest = root / channel
                subprocess.run(["python3", str(REPO / "packaging/stage.py"), "--binary", str(binary), "--dest", str(dest), "--channel", channel], check=True)
                prefix = "app" if channel == "flatpak" else "usr"
                files = [p.relative_to(dest).as_posix() for p in dest.rglob("*") if p.is_file()]
                assert files and all(path.startswith(prefix + "/") for path in files)
                assert not any(".filescope-install" in path or "/home/" in path or "/local/" in path for path in files)
                assert (dest / prefix / "bin/filescope").stat().st_mode & 0o777 == 0o755
                metadata = json.loads((dest / prefix / "share/filescope/distribution.json").read_text())
                assert metadata["update_owner"] == owner and metadata["version"] == version
                desktop = (dest / prefix / f"share/applications/{APP_ID}.desktop").read_text()
                assert f"Exec={'filescope' if channel == 'flatpak' else '/usr/bin/filescope'} %U" in desktop
                assert (dest / prefix / f"share/metainfo/{APP_ID}.metainfo.xml").is_file()
                if channel != "flatpak":
                    service = (dest / prefix / f"share/dbus-1/services/{APP_ID}.service").read_text()
                    assert "Exec=/usr/bin/filescope --gapplication-service" in service

    def test_tarball_migration_detects_shadowing_without_deleting(self):
        with tempfile.TemporaryDirectory(prefix="filescope-migration-") as directory:
            home = Path(directory)
            binary = home / ".local/bin/filescope"
            desktop = home / f".local/share/applications/{APP_ID}.desktop"
            for path in [binary, desktop]:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("user-owned previous installation")
            result = subprocess.run(["python3", str(REPO / "packaging/check-migration.py"), "--home", str(home), "--json"], text=True, capture_output=True)
            assert result.returncode == 1, result.stderr
            shadows = json.loads(result.stdout)
            assert str(binary) in shadows and str(desktop) in shadows
            assert binary.read_text() == desktop.read_text() == "user-owned previous installation"


if __name__ == "__main__":
    unittest.main()
