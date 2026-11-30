#!/usr/bin/env python3
"""Actual package transactions; only packaging/native.py's disposable containers may run this."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tarfile
import time

APP_ID = "dev.filescope.Filescope"


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def state(home):
    return {str(path.relative_to(home)): hashlib.sha256(path.read_bytes()).hexdigest() for path in home.rglob("*") if path.is_file()}


def receipt_probe(binary, home):
    installed = home / ".local/bin/filescope"
    installed.parent.mkdir(parents=True)
    shutil.copy2(binary, installed)
    sha = hashlib.sha256(installed.read_bytes()).hexdigest()
    installed.with_name(".filescope-install").write_text(f"filescope-user-install-v1\n{sha}\n{sha}\n")
    return json.loads(subprocess.check_output([str(installed), "--installation-info"], text=True, env={**os.environ, "HOME": str(home)}))


def desktop_startup(work, env, binary=Path("/usr/bin/filescope")):
    runtime = work / "runtime"
    runtime.mkdir(mode=0o700)
    folder = work / "folder"
    folder.mkdir()
    (folder / "notes.txt").write_text("isolated installed-artifact fixture")
    env = {**env, "XDG_RUNTIME_DIR": str(runtime), "GDK_BACKEND": "broadway", "BROADWAY_DISPLAY": ":1", "ADW_DISABLE_PORTAL": "1", "GIO_USE_VFS": "local", "GTK_A11Y": "none", "GSETTINGS_BACKEND": "memory"}
    daemon = subprocess.Popen(["gtk4-broadwayd", "--unixsocket", str(work / "broadway-http.sock"), ":1"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        deadline = time.monotonic() + 5
        while not any(runtime.glob("broadway*.socket")):
            assert daemon.poll() is None and time.monotonic() < deadline
            time.sleep(.02)
        gui = subprocess.run(["dbus-run-session", "--", str(binary), str(folder)], env={**env, "FILESCOPE_SHOT": str(work / "startup.png")}, text=True, capture_output=True, timeout=15)
        assert gui.returncode == 0, gui.stderr
        service = subprocess.run(["dbus-run-session", "--", "gdbus", "introspect", "--session", "--dest", APP_ID, "--object-path", "/dev/filescope/SearchProvider"], env=env, text=True, capture_output=True, timeout=15)
        assert service.returncode == 0 and "org.gnome.Shell.SearchProvider2" in service.stdout, service.stderr
    finally:
        daemon.terminate()
        daemon.wait(timeout=5)


def package_check(package, family, result, tarball=None):
    assert os.environ.get("FILESCOPE_PACKAGE_TRANSACTION") == "1"
    assert Path("/.dockerenv").exists() or Path("/run/.containerenv").exists(), "Refusing host package transactions"
    owner = "apt" if family == "deb" else "dnf"
    with tempfile.TemporaryDirectory(prefix="filescope-installed-package-") as directory:
        work = Path(directory)
        home = work / "home"
        fixtures = {".config/filescope/settings": "automatic_updates=false\nview_mode=list\nrestore_session=false\n", ".config/gtk-3.0/bookmarks": "file:///tmp/remembered Remembered\n", ".config/mimeapps.list": "[Default Applications]\ninode/directory=previous.desktop;\n", ".local/bin/filescope": "previous user binary\n", f".local/share/applications/{APP_ID}.desktop": "previous user launcher\n", ".local/share/applications/previous.desktop": "[Desktop Entry]\nType=Application\nName=Previous file manager\nExec=/bin/true %U\nMimeType=inode/directory;\n"}
        for relative, text in fixtures.items():
            path = home / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        before = state(home)
        os.environ.update(HOME=str(home), XDG_CONFIG_HOME=str(home / ".config"), XDG_DATA_HOME=str(home / ".local/share"), GIO_USE_VFS="local", GTK_A11Y="none", GSETTINGS_BACKEND="memory")
        if family == "deb":
            run("apt-get", "update", "-qq")
            unpacked = work / "previous"
            run("dpkg-deb", "-R", str(package), str(unpacked))
            control = unpacked / "DEBIAN/control"
            version = output("dpkg-deb", "-f", str(package), "Version")
            control.write_text(control.read_text().replace("Version: " + version, "Version: " + version.split("-")[0] + "~transaction-test0"))
            old = work / "previous.deb"
            run("dpkg-deb", "--build", "--root-owner-group", str(unpacked), str(old))
            run("apt-get", "install", "-y", "--no-install-recommends", str(old))
            assert state(home) == before
            run("apt-get", "install", "-y", "--no-install-recommends", str(package))
            assert output("dpkg-query", "-W", "-f=${Version}", "filescope") == version
            run("apt-get", "remove", "-y", "filescope")
            assert not Path("/usr/bin/filescope").exists() and state(home) == before
            assert not Path("/usr/libexec/filescope/rclone").exists()
            assert not Path("/usr/libexec/filescope/rclone-runtime.json").exists()
            run("apt-get", "install", "-y", "--no-install-recommends", str(package))
            run("apt-get", "install", "-y", "--reinstall", "--no-install-recommends", str(package))
            owned = output("dpkg-query", "-L", "filescope").splitlines()
        else:
            previous = next(package.parent.glob("filescope-*-0.transaction*.rpm"))
            run("dnf", "install", "-y", "--setopt=install_weak_deps=False", str(previous))
            assert state(home) == before
            run("dnf", "upgrade", "-y", "--setopt=install_weak_deps=False", str(package))
            assert output("rpm", "-q", "--qf", "%{RELEASE}", "filescope").startswith("1.")
            run("dnf", "remove", "-y", "--noautoremove", "filescope")
            assert not Path("/usr/bin/filescope").exists() and state(home) == before
            assert not Path("/usr/libexec/filescope/rclone").exists()
            assert not Path("/usr/libexec/filescope/rclone-runtime.json").exists()
            run("dnf", "install", "-y", "--setopt=install_weak_deps=False", str(package))
            run("dnf", "reinstall", "-y", str(package))
            owned = output("rpm", "-ql", "filescope").splitlines()
        assert state(home) == before, "Package transaction modified user preferences/bookmarks/defaults or old install"
        assert output("xdg-mime", "query", "default", "inode/directory") == "previous.desktop", "Package changed the existing default file manager"
        assert all(path == "/." or path == "/usr" or path.startswith("/usr/") for path in owned)
        assert not any(path.startswith("/usr/local/") or ".filescope-install" in path for path in owned)
        run("/usr/bin/filescope", "--update-probe", env={**os.environ, "LD_BIND_NOW": "1"})
        info = json.loads(output("/usr/bin/filescope", "--installation-info"))
        assert info["update_owner"] == owner and info["self_update_allowed"] is False, info
        assert owner in info["reason"]
        copied = receipt_probe(Path("/usr/bin/filescope"), work / "ownership-home")
        assert copied["update_owner"] == owner and copied["self_update_allowed"] is False, "A managed binary accepted a forged per-user receipt"
        metadata = json.loads(Path("/usr/share/filescope/distribution.json").read_text())
        assert metadata["version"] == info["version"] and metadata["update_owner"] == owner
        assert "connection_runtime" not in metadata
        assert not Path("/usr/libexec/filescope/rclone").exists()
        desktop = Path(f"/usr/share/applications/{APP_ID}.desktop").read_text()
        assert "Exec=/usr/bin/filescope %U" in desktop
        migration = subprocess.run(["/usr/bin/filescope-migration-check", "--json"], capture_output=True, text=True)
        assert migration.returncode == 1 and str(home / ".local/bin/filescope") in json.loads(migration.stdout)
        assert state(home) == before
        tarball_test = False
        archives = [tarball] if tarball else list((package.parent / "tarball").glob("*.tar.gz"))
        for archive in archives:
            with tarfile.open(archive) as bundle:
                extracted = work / "tarball-extracted"
                extracted.mkdir()
                bundle.extractall(extracted, filter="data")
                entry = next(member for member in bundle if member.name.endswith("/filescope") and member.isfile())
                tarball_binary = work / "tarball-binary"
                tarball_binary.write_bytes(bundle.extractfile(entry).read())
                tarball_binary.chmod(0o755)
            portable = receipt_probe(tarball_binary, work / "tarball-home")
            assert portable["update_owner"] == "user-installer" and portable["self_update_allowed"] is True
            installer = next(extracted.glob("*/install.sh"))
            local_home = work / "tarball-installed-home"
            settings = local_home / ".config/filescope/settings"
            settings.parent.mkdir(parents=True)
            settings.write_text("automatic_updates=false\nrestore_session=false\n")
            local_env = {**os.environ, "HOME": str(local_home), "XDG_CONFIG_HOME": str(local_home / ".config"), "XDG_DATA_HOME": str(local_home / ".local/share")}
            run("sh", str(installer), env=local_env)
            local_binary = local_home / ".local/bin/filescope"
            installed = json.loads(subprocess.check_output([str(local_binary), "--installation-info"], env=local_env, text=True))
            assert installed["update_owner"] == "user-installer" and installed["self_update_allowed"] is True
            run("sh", str(installer), "--uninstall", env=local_env)
            assert not local_binary.exists()
            assert settings.read_text() == "automatic_updates=false\nrestore_session=false\n"
            tarball_test = True
        if family == "deb":
            run("apt-get", "install", "-y", "--no-install-recommends", "desktop-file-utils", "appstream", "libgtk-4-bin", "libglib2.0-bin")
        else:
            run("dnf", "install", "-y", "--setopt=install_weak_deps=False", "desktop-file-utils", "appstream", "gtk4", "glib2", "dbus-tools", "dbus-daemon")
        run("desktop-file-validate", f"/usr/share/applications/{APP_ID}.desktop")
        run("appstreamcli", "validate", "--no-net", f"/usr/share/metainfo/{APP_ID}.metainfo.xml")
        desktop_startup(work, os.environ.copy())
        if tarball_test:
            tarball_gui = work / "tarball-startup"
            tarball_gui.mkdir()
            desktop_startup(tarball_gui, os.environ.copy(), tarball_binary)
        report = {"owner": owner, "version": info["version"], "install": True, "uninstall_reinstall": True, "preserved_user_state": True,
                  "previous_default_retained": True,
                  "managed_packages_cannot_self_replace": True, "tarball_migration_detects_shadowing": True,
                  "tarball_receipt_contract": tarball_test, "isolated_gtk_startup": True, "installed_search_dbus_activation": True,
                  "real_tarball_installer_and_uninstall": tarball_test,
                  "upgrade": "synthetic lower-version native fixture", "physical_desktop_validation": "pending"}
        result.write_text(json.dumps(report, indent=2) + "\n")
        print(json.dumps(report))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("family", choices=["deb", "rpm"])
    parser.add_argument("package", type=Path)
    parser.add_argument("--result", type=Path, required=True)
    parser.add_argument("--tarball", type=Path)
    args = parser.parse_args()
    package_check(args.package.resolve(strict=True), args.family, args.result, args.tarball)
