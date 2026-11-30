#!/usr/bin/env python3
"""Report old per-user registrations which can shadow native packages; delete nothing."""
import argparse
import json
import os
from pathlib import Path

APP_ID = "dev.filescope.Filescope"


def shadowing(home, data):
    candidates = [home / ".local/bin/filescope", data / f"applications/{APP_ID}.desktop",
                  data / f"dbus-1/services/{APP_ID}.service",
                  data / "dbus-1/services/org.freedesktop.impl.portal.desktop.filescope.service",
                  data / f"gnome-shell/search-providers/{APP_ID}.search-provider.ini"]
    return [str(path) for path in candidates if path.exists() or path.is_symlink()]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--home", type=Path, default=Path.home())
    parser.add_argument("--data-home", type=Path)
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    configured = Path(os.environ.get("XDG_DATA_HOME", ""))
    data = args.data_home or (configured if configured.is_absolute() and args.home == Path.home() else args.home / ".local/share")
    found = shadowing(args.home, data)
    if args.json:
        print(json.dumps(found))
    elif found:
        print("Older per-user files can shadow the system package:")
        print("\n".join(found))
        print("Review them and use their original installer to remove them. Settings and bookmarks should be retained. No files were changed.")
    else:
        print("No per-user executable or desktop/D-Bus registration shadows the system package.")
    raise SystemExit(bool(found))
