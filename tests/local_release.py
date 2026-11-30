#!/usr/bin/env python3
"""Local release artifacts need no connection helper or account configuration."""
import json
from pathlib import Path
import subprocess
import tarfile
import tempfile
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[1]


class LocalRelease(unittest.TestCase):
    def test_native_metadata_is_local_only(self):
        for name in ["packaging/debian/control", "packaging/rpm/filescope.spec"]:
            metadata = (ROOT / name).read_text()
            self.assertNotIn("gnome-keyring", metadata)
            self.assertNotIn("optional network access", metadata)

    def test_local_packages_and_archive_need_only_the_application(self):
        version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
        with tempfile.TemporaryDirectory(prefix="filescope-local-release-") as directory:
            root = Path(directory)
            binary = root / "filescope"
            binary.write_text(f"#!/bin/sh\nprintf 'filescope-update-v1\\n{version}\\nx86_64\\n'\n")
            binary.chmod(0o755)
            for channel in ["deb", "rpm", "flatpak"]:
                dest = root / channel
                subprocess.run(["python3", str(ROOT / "packaging/stage.py"), "--binary", str(binary),
                                "--dest", str(dest), "--channel", channel], check=True, capture_output=True)
                prefix = dest / ("app" if channel == "flatpak" else "usr")
                metadata = json.loads((prefix / "share/filescope/distribution.json").read_text())
                self.assertNotIn("connection_runtime", metadata)
                self.assertFalse((prefix / "libexec/filescope").exists())
                self.assertEqual((prefix / "bin/filescope").read_bytes(), binary.read_bytes())
            output = root / "release"
            subprocess.run(["python3", str(ROOT / "packaging/release.py"), "--binary", str(binary),
                            "--output", str(output)], check=True, capture_output=True)
            with tarfile.open(next(output.glob("*.tar.gz"))) as archive:
                self.assertFalse(any("rclone" in name or name.endswith("/runtime.py") for name in archive.getnames()))


if __name__ == "__main__":
    unittest.main()
