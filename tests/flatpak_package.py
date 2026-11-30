#!/usr/bin/env python3
"""Private-install/GTK/file-action probes for the local Flatpak feasibility bundle."""
import argparse
import atexit
import json
import os
from pathlib import Path
import signal
import shutil
import subprocess
import sys
import tempfile
import time

APP_ID = "dev.filescope.Filescope"


def stop(process):
    if process.poll() is None:
        os.killpg(process.pid, signal.SIGTERM)
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait()


def app_command(work, command="filescope"):
    options = ["flatpak", "--user", "run", "--branch=candidate", "--arch=x86_64", "--no-documents-portal", "--no-a11y-bus", "--unshare=network",
               "--socket=wayland", "--nosocket=x11", "--nosocket=fallback-x11", "--nofilesystem=home", "--nofilesystem=host", "--nofilesystem=/media", "--nofilesystem=/run/media"]
    for path in [work / "home/Documents", work / "app-config", work / "app-data", work / "app-cache"]:
        options += ["--filesystem=" + str(path)]
    runtime = Path(os.environ["FILESCOPE_FLATPAK_RUNTIME"])
    options += ["--filesystem=" + str(runtime)]
    if os.environ.get("FILESCOPE_FLATPAK_REVOKE_TRASH") == "1":
        options += ["--nofilesystem=xdg-data/Trash"]
    for key, value in {"HOME": work / "home", "XDG_CONFIG_HOME": work / "app-config", "XDG_DATA_HOME": work / "app-data", "XDG_CACHE_HOME": work / "app-cache", "XDG_RUNTIME_DIR": runtime, "GDK_BACKEND": "wayland", "WAYLAND_DISPLAY": "wayland-filescope", "GSK_RENDERER": "cairo", "GSETTINGS_BACKEND": "memory", "GTK_A11Y": "none", "ADW_DISABLE_PORTAL": "1", "GIO_USE_VFS": "local"}.items():
        options += ["--env=" + key + "=" + str(value)]
    return options + ["--command=" + command, APP_ID]


def inside(work):
    from gi.repository import Gio, GLib
    assert os.environ.get("FILESCOPE_FLATPAK_TEST") == str(work)
    assert "/tmp/" in os.environ["DBUS_SESSION_BUS_ADDRESS"]
    folder = work / "home/Documents"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "original.txt").write_text("unchanged original file")
    log_path = work / "application.log"
    log = log_path.open("w")
    process = subprocess.Popen(app_command(work) + [str(folder)], stdout=log, stderr=subprocess.STDOUT, text=True, start_new_session=True)
    context = GLib.MainContext.default()
    deadline = time.monotonic() + 15

    def until(condition):
        while not condition():
            while context.pending():
                context.iteration(False)
            assert process.poll() is None, log_path.read_text()
            if time.monotonic() >= deadline:
                names = bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "ListNames", None, None, Gio.DBusCallFlags.NONE, 500, None).unpack()[0]
                details = []
                for path in ["/dev/filescope/Filescope", "/dev/filescope/Filescope/window"]:
                    try:
                        details.append(bus.call_sync(APP_ID, path, "org.freedesktop.DBus.Introspectable", "Introspect", None, None, Gio.DBusCallFlags.NO_AUTO_START, 500, None).unpack()[0])
                    except GLib.Error as error:
                        details.append(str(error))
                raise AssertionError("Flatpak GTK action did not settle: " + str(names) + str(details) + log_path.read_text()[-3000:])
            time.sleep(.01)

    try:
        bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        def exported():
            try:
                reply = bus.call_sync(APP_ID, "/dev/filescope/Filescope/window/1", "org.gtk.Actions", "List", None, None, Gio.DBusCallFlags.NO_AUTO_START, 250, None)
                return "new-folder" in reply.unpack()[0]
            except GLib.Error:
                return False
        until(exported)
        actions = Gio.DBusActionGroup.get(bus, APP_ID, "/dev/filescope/Filescope/window/1")
        until(lambda: actions.has_action("new-folder") and actions.get_action_enabled("new-folder"))
        if os.environ.get("FILESCOPE_FLATPAK_REVOKE_TRASH") == "1":
            before = {path: path.read_bytes() for path in folder.iterdir() if path.is_file()}
            actions.activate_action("select-all", None)
            until(lambda: actions.get_action_enabled("trash"))
            actions.activate_action("trash", None)
            finish = time.monotonic() + 1
            while time.monotonic() < finish:
                while context.pending(): context.iteration(False)
                time.sleep(.01)
            assert all(path.read_bytes() == data for path, data in before.items())
            assert not list((work / "host-data/Trash/info").iterdir()), "Revoked binding moved data into invisible Trash"
            assert not actions.get_action_enabled("undo"), "Blocked Trash recorded successful history"
            bus.call_sync(APP_ID, "/dev/filescope/Filescope", "org.freedesktop.Application", "Open", GLib.Variant("(asa{sv})", (["trash:///"], {})), None, Gio.DBusCallFlags.NONE, 1000, None)
            until(lambda: not actions.get_action_enabled("new-folder"))
            return {"revoked_trash_binding_preserves_sources": True}
        actions.activate_action("new-folder", None)
        created = folder / "New Folder"
        until(created.exists)
        until(lambda: actions.get_action_enabled("trash"))
        actions.activate_action("trash", None)
        until(lambda: not created.exists())
        bus.call_sync(APP_ID, "/dev/filescope/Filescope", "org.freedesktop.Application", "Open", GLib.Variant("(asa{sv})", (["trash:///"], {})), None, Gio.DBusCallFlags.NONE, 1000, None)
        until(lambda: not actions.get_action_enabled("new-folder"))
        actions.activate_action("select-all", None)
        until(lambda: actions.get_action_enabled("undo"))
        actions.activate_action("undo", None)
        until(created.exists)
        assert (folder / "original.txt").read_text() == "unchanged original file"
        return {"installed_gtk_startup": True, "product_new_folder": True, "product_trash_browse_undo": True}
    finally:
        stop(process)
        log.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--installation", type=Path, required=True)
    parser.add_argument("--build", type=Path, required=True)
    parser.add_argument("--bundle", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--inside", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    work = args.work.resolve()
    if args.inside:
        print(json.dumps(inside(work)))
        raise SystemExit(0)
    work.mkdir(parents=True, exist_ok=False)
    for name in ["home/Documents", "host-config", "host-data/Trash/files", "host-data/Trash/info", "host-cache", "app-config/filescope", "app-data/applications", "app-cache"]:
        (work / name).mkdir(parents=True, exist_ok=True)
    for path in [work / "host-data/Trash", work / "host-data/Trash/files", work / "host-data/Trash/info"]:
        path.chmod(0o700)
    runtime = Path(tempfile.mkdtemp(prefix="fs-flatpak-"))
    atexit.register(shutil.rmtree, runtime, ignore_errors=True)
    os.environ["FILESCOPE_FLATPAK_RUNTIME"] = str(runtime)
    (work / "app-config/filescope/settings").write_text("automatic_updates=false\nrestore_session=false\n")
    env = {**os.environ, "FLATPAK_USER_DIR": str(args.installation.resolve()), "HOME": str(work / "home"), "XDG_CONFIG_HOME": str(work / "host-config"), "XDG_DATA_HOME": str(work / "host-data"), "XDG_CACHE_HOME": str(work / "host-cache"), "XDG_RUNTIME_DIR": str(runtime), "WAYLAND_DISPLAY": "wayland-filescope", "FILESCOPE_FLATPAK_TEST": str(work)}
    for name in ["FILESCOPE_SHOT", "FILESCOPE_SHOT_VIEW", "FILESCOPE_DEMO"]:
        env.pop(name, None)
    install = ["dbus-run-session", "--", "flatpak", "--user", "install", "--bundle", "--reinstall", "-y", "--noninteractive", "--no-deps", "--no-related", str(args.bundle.resolve())]
    subprocess.run(install, check=True, env=env)
    info = json.loads(subprocess.check_output(app_command(work) + ["--installation-info"], env=env, text=True))
    assert info["update_owner"] == "flatpak" and info["self_update_allowed"] is False
    subprocess.run(app_command(work) + ["--update-probe"], check=True, env=env)
    subprocess.run(app_command(work, "/usr/bin/test") + ["!", "-e", "/app/libexec/filescope/rclone"], check=True, env=env)
    container = "filescope-wayland-" + runtime.name
    server_log = (work / "wayland.log").open("w")
    server = subprocess.Popen(["docker", "run", "--rm", "--name", container, "--network=none", "--user", f"{os.getuid()}:{os.getgid()}", "--mount", f"type=bind,src={runtime},dst=/runtime", "--env", "XDG_RUNTIME_DIR=/runtime", "filescope-wayland-proof:local", "weston", "--backend=headless", "--renderer=pixman", "--no-config", "--shell=kiosk-shell.so", "--socket=wayland-filescope", "--idle-time=0"], stdout=server_log, stderr=subprocess.STDOUT, text=True, start_new_session=True)
    try:
        deadline = time.monotonic() + 5
        while not (runtime / "wayland-filescope").exists():
            assert server.poll() is None and time.monotonic() < deadline, (work / "wayland.log").read_text()
            time.sleep(.02)
        child = subprocess.run(["dbus-run-session", "--", "/usr/bin/python3", str(Path(__file__).resolve()), *sys.argv[1:], "--inside"], env=env, text=True, capture_output=True, timeout=25)
        assert child.returncode == 0, child.stdout + child.stderr
        result = json.loads(child.stdout.strip().splitlines()[-1])
        revoked = subprocess.run(["dbus-run-session", "--", "/usr/bin/python3", str(Path(__file__).resolve()), *sys.argv[1:], "--inside"], env={**env, "FILESCOPE_FLATPAK_REVOKE_TRASH": "1"}, text=True, capture_output=True, timeout=25)
        assert revoked.returncode == 0, revoked.stdout + revoked.stderr
        result.update(json.loads(revoked.stdout.strip().splitlines()[-1]))
    finally:
        stop(server)
        subprocess.run(["docker", "rm", "-f", container], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        server_log.close()
    settings = work / "app-config/filescope/settings"
    preserved = settings.read_bytes()
    subprocess.run(["dbus-run-session", "--", "flatpak", "--user", "uninstall", "-y", "--noninteractive", APP_ID + "//candidate"], check=True, env=env)
    assert settings.read_bytes() == preserved
    subprocess.run(install, check=True, env=env)
    result.update({"version": info["version"], "update_owner": "flatpak", "self_update_allowed": False, "uninstall_reinstall_preserved_settings": settings.read_bytes() == preserved, "physical_host_integration": "pending"})
    (work / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result))
