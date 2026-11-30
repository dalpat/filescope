# filescope

A fast, nice-looking **file manager** for Linux. Browse your files as a spacious
icon grid or a detailed list, open tabs, preview with Space, mount drives (NTFS
included), and manage files — all with a native GNOME look that follows your
GTK/icon theme.

Built with **Rust + GTK4 + libadwaita**.

![status](https://img.shields.io/badge/status-alpha-orange)

**0.9.0** adds safer closing, terminal clipboard actions, richer previews, and
browsing fixes. See the [changelog](CHANGELOG.md).

**0.8.1** fixed overlapping cards in This PC. See the
[release notes](https://github.com/dalpat/filescope/releases/tag/v0.8.1).
Filescope keeps the x86_64 tarball channel. Native packages and Flatpak are planned for 0.10.0.
An application build alone does not establish installed-tarball acceptance.

Filescope supports **Wayland desktops only**. X11 is outside this release's
support scope. Manual desktop and tarball install/upgrade acceptance are deferred.
A terminal-link integration test fails for a quoted path containing spaces and
Japanese characters; the cause is not confirmed. This is an accepted known issue
for this release.

## Screenshots

<p align="center">
  <img src="docs/screenshots/grid.png" width="860"
       alt="filescope icon grid with image thumbnails, and a places / bookmarks / devices sidebar">
</p>
<p align="center"><em>Icon grid with live image thumbnails, and a places / bookmarks / devices sidebar.</em></p>

<p align="center">
  <img src="docs/screenshots/list.png" width="860"
       alt="filescope detailed list view with sortable Name / Size / Modified columns">
</p>
<p align="center"><em>Sortable detailed list view — Name / Size / Modified, folders first.</em></p>

<p align="center">
  <img src="docs/screenshots/thispc.png" width="860"
       alt="filescope This PC view: drives shown as cards with capacity bars and free space">
</p>
<p align="center"><em>“This PC” — every drive as a card with a capacity bar and free space, the way Windows Explorer does it (and most Linux file managers don't).</em></p>

> Screenshots use a synthetic demo folder and synthetic drives — no real files or volumes.

## What it does

- **Places + bookmarks + devices sidebar** — Home and your XDG folders, a
  **This PC** overview, a **Trash** view, your **bookmarks** (Nautilus-style,
  Ctrl+D to add), and a live **Devices** list of every drive/partition.
- **Trash** — browse what you've deleted with where it came from and when,
  **Restore** any item back to its original place (never clobbering something
  that took the name back), or **Empty Trash**.
- **Remembers your setup** — view mode, zoom, sort, show-hidden, and window size
  are restored next launch.
- **Tabs** — each tab is an independent folder with its own history and
  breadcrumb (Ctrl+T new, Ctrl+W close). **Ctrl+Shift+T** reopens the last closed
  tab. **Restore Tabs on Startup** in the main menu is optional and off by
  default; it restores locations and preview settings, without restarting shells
  or replaying operations. An unavailable saved location offers Retry.
- **Compact navigation header** — Back/Forward, breadcrumbs, Search, View options
  and the main menu share one row. View options contains sorting and zoom; the
  main menu keeps New Tab and Parent Folder. The sidebar folds away in narrow windows.
- **Path completion** — **Ctrl+L** replaces header breadcrumbs with a selected
  path field; Enter opens the folder and Escape restores breadcrumbs. The picker
  shares the same completion. Use absolute paths, `~/`, file URIs, arrows and Tab.
- **Optional Open/Save dialogs** — turn on **Use Filescope for Open/Save Dialogs**
  in the main menu to use Filescope in applications that support the FileChooser
  portal. Changes apply automatically; turning it off restores your previous
  chooser. Finish active desktop dialogs or screen sharing before changing it.
  Dialogs include Back/Forward/Up, remembered places per calling application,
  **Ctrl+F** search, previews, and a selection basket for opening files from
  several folders. Save preserves the exact name, offers an explicit extension
  suggestion, and checks overwrite decisions again before returning a destination.
- **GNOME Overview search** — find visible file and folder names under your home
  directory using GNOME's LocalSearch/Tracker index, then open their parent folder
  with the result selected. Results show file-type icons and readable parent paths.
  Exact names rank first; dependency directories rank lower, with folders and name
  prefixes preferred within each group. Up to 100 results are returned, and typing
  more queries the index again. Coverage follows GNOME's configured Search Locations
  under Home. Newly created files may take time to be indexed. Requires `tinysparql`
  (or `tracker3`); if the index is unavailable, a bounded four-level, 20-result scan
  is used instead. Clicking the provider heading or “more” opens a results tab
  with the query preserved. **Ctrl+F** searches the current folder and its indexed
  descendants in the same ranked list. Use **Load more results** to go beyond the
  Overview limit, or right-click a result → **Open Containing Folder**. Clearing
  the query or closing search restores the folder; Back restores a search after
  navigating into a result. Search shows a notice when only the limited fallback
  is available. Search scopes opened through folder symlinks resolve to their
  indexed targets. Sort controls are disabled while results use relevance order
  and become available again in ordinary folder views.
  Enable filescope in GNOME Settings → Search if needed. Installing or removing
  filescope also installs or removes its search provider and D-Bus service.
- **Grid, List & Columns views** — choose from the view menu. Columns shows
  the current folder alongside up to two ancestors, then adds columns as you
  browse deeper. Select a folder to show its children; Left/Right moves focus
  between columns. Drag the dividers to resize, and scroll horizontally for
  deeper paths. File actions use only the focused column. Selecting a file
  opens the existing preview pane. View choice is remembered across launches.
- **Zoom in/out** (Ctrl +/−) — large icons and real
  **image thumbnails** (decoded off the UI thread, so image folders never hang),
  or a sortable Name / Size / Modified list.
- **Space to preview** — macOS Quick-Look style: press Space on a file for an
  instant image / text / info preview; Space or Escape dismisses it.
- **Update checks** — check for stable releases automatically or from the menu,
  review release notes, and approve installation. Verified updates replace only
  registered per-user installations; restart waits for file operations and shells.
  See [update packaging and limitations](packaging/UPDATES.md).
- **Resizable preview pane** (`Ctrl+Shift+P`) — drag its divider to give text,
  images and file details more room. Text stays unwrapped unless you turn on
  **Wrap**; long unwrapped lines scroll horizontally. Images fit the width and
  reload at a suitable resolution. Each tab keeps its pane width when hidden.
- **Terminal pane** (`Ctrl+Backtick`) — keep a shell inside each tab. Ctrl+click
  paths and web links in its output, or use their context menu. Paths open in
  the owning tab while the shell keeps its working directory. Hiding the pane
  retains the session; closing the tab stops it.
- **This PC** — a Windows-Explorer-style drives overview with a capacity bar and
  "X free of Y" for each volume. Its sidebar entry has a separate group. Missing
  recent files release their layout positions instead of leaving blank gaps.
- **Mount & unmount drives** — click an unmounted partition to mount it; NTFS
  volumes fall back to **ntfs-3g** automatically when the system mount can't
  handle them. Eject/unmount from the sidebar.
- **File operations** — copy, cut, paste, rename, new folder, move-to-Trash,
  permanent delete, properties, open, open-with, and **Open Terminal Here**
  (`Ctrl+.`) — from the toolbar, right-click menu, or keyboard.
  Right-click → **Copy Path** copies full paths as text, one per selected item;
  right-click empty space to copy the current folder's path.
- **Batch rename** — select several files and press F2 for a live naming preview.
  Use numbering, literal find/replace, or text around the original-name token;
  extensions are preserved by default. Conflicts are checked before applying,
  and one Undo restores the successful changes together.
- **Background operations** — copy / move / delete run on a worker thread with a
  live **progress bar** and **Cancel**, so the window never freezes on a big
  transfer. Name clashes raise a **conflict dialog** (Replace / Skip / Keep Both,
  with “apply to all”). Feedback distinguishes unknown totals, stalls and cancellation. **Retry Failed** retries eligible failed selections, rechecks
  conflicts and leaves completed transfers alone.
- **Undo / redo** (`Ctrl+Z` / `Ctrl+Shift+Z`) — take back a move, copy, rename,
  new folder, or an accidental trash (restored from the Trash). Permanent deletes
  aren’t undoable, and neither is a conflict you chose to *Replace* — those are
  the only things filescope won’t promise to bring back.
- **Archives** — **Extract Here** for `.zip`, `.tar.*`, `.tgz`, `.7z`, `.rar`
  (into a folder named after the archive), and **Compress…** the selection to
  `.zip` / `.tar.gz` / `.tar.xz`. Runs in the background with a Cancel button.
- **Drag & drop** — drag a selection onto a **folder to drop it inside** (the
  folder highlights as you hover), onto empty space for the current folder, or
  into another tab or app. Like Nautilus, it **moves within the same filesystem
  and copies across** — hold **Ctrl** to force copy or **Shift** to force move.
  Interoperates with other apps via `text/uri-list`.
- **System clipboard** — Copy / Cut / Paste use the real desktop clipboard
  (`x-special/gnome-copied-files` + `text/uri-list`), so you can copy in
  filescope and paste in Files/Nautilus (and vice-versa).
- **Theming** — file icons follow your **icon theme**; libadwaita follows the
  system **light/dark** preference and **accent colour**.

## Keyboard shortcuts

| | |
|---|---|
| `Alt+←` / `Alt+→` / `Alt+↑` | Back / Forward / Up |
| `←` / `→` in Columns | Focus previous / next column |
| `Enter` / double-click | Open |
| `Space` | Preview (Quick Look) |
| `Ctrl+Shift+P` | Toggle preview pane |
| `Ctrl+Backtick` | Toggle terminal pane |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / Cut / Paste |
| `F2` | Rename (in place, on the item) |
| `Delete` / `Shift+Delete` | Trash / Delete permanently |
| `Ctrl+Shift+N` | New folder |
| `Ctrl+T` / `Ctrl+W` | New tab / Close tab |
| `Ctrl+Shift+T` | Reopen last closed tab |
| `Ctrl+Z` / `Ctrl+Shift+Z` | Undo / Redo |
| `Ctrl+A` | Select all |
| `Ctrl+H` | Show hidden files |
| `Ctrl+D` | Bookmark this folder |
| `Ctrl+.` | Open terminal in this folder |
| `Ctrl++` / `Ctrl+-` | Zoom in / out |
| `Ctrl+L` | Edit path |
| `F5` / `Ctrl+R` | Refresh |

## Install (prebuilt — no build tools needed)

Grab the latest tarball from the [**Releases**](../../releases) page and run its
installer. The x86_64 Linux build requires glibc 2.39+, GTK 4.16+, libadwaita 1.5+,
and VTE's GTK4 library (VTE 0.70+) — **no compiler, no Rust, no `-dev` packages**. On Debian/Ubuntu,
the VTE runtime package is `libvte-2.91-gtk4-0`; GTK3-only VTE does not satisfy it:

```sh
tar -xzf filescope-*-x86_64-linux.tar.gz
cd filescope-*-x86_64-linux
./install.sh          # run as yourself; authenticates for shared desktop registrations
```

Then search **filescope** in the Activities Overview, or run `filescope`. Prefer
not to install? Just run `./filescope` from the extracted folder. Remove it with
`./install.sh --uninstall`.

Upgrading from the published 0.6.0 build? Run the new tarball's installer once
to gain in-app updates and optional file-picker registration. The picker stays
disabled until you enable it from the main menu. In-app updates require `curl`.

> Mounting **NTFS** drives via the fallback path uses `ntfs-3g` (and `pkexec` for
> the auth prompt) — install the `ntfs-3g` package if your distro doesn't ship it.

## Build & run

Building **from source** also requires the GTK4, libadwaita, and VTE GTK4 development packages:

```sh
sudo apt-get install -y build-essential pkg-config libgtk-4-dev libadwaita-1-dev libvte-2.91-gtk4-dev
```

Then:

```sh
cargo run                       # launch (opens This PC)
cargo run -- ~/Downloads        # launch and open a folder
cargo build --release
```

### Install as a desktop app (from source)

```sh
./install.sh             # build in release + install the launcher and icon
./install.sh --uninstall # remove them again
```

This builds the release binary and drops it, a `.desktop` launcher, and the app
icon under your per-user XDG directories (`~/.local/bin`,
`~/.local/share/applications`, `~/.local/share/icons`). GNOME search registration
goes in `/usr/local/share/gnome-shell/search-providers`, because GNOME ignores
the per-user data directory for providers. Optional file picker discovery goes
in `/usr/share/xdg-desktop-portal/portals`; installation does not enable it.
These shared registrations require administrator authentication;
run the installer as yourself, not with `sudo`. Updates with unchanged
registrations need no authentication. Uninstall restores chooser preferences
before removing per-user files, and keeps shared portal discovery for other users.
The D-Bus services stay under
`$XDG_DATA_HOME/dbus-1/services` (normally `~/.local/share/dbus-1/services`). The
launcher uses the app's own ID (`dev.filescope.Filescope`) and registers
filescope as a folder handler, so you can also *Open With → filescope* on a
folder.

## Test

```sh
cargo test
# Isolated GTK regressions, including picker, Trash and This PC:
python3 tests/gtk.py --list
python3 tests/gtk.py 'window::picker::tests::*'
# Optional X11-only regression harness; outside release support (requires Xvfb):
python3 tests/launch.py
# Installer regression checks (requires bubblewrap and system Python with PyGObject):
python3 tests/install.py
# Automatic chooser switching and recovery on a private bus (requires xdg-desktop-portal and PyGObject):
cargo build
/usr/bin/python3 tests/picker_reload.py target/debug/filescope
# Real index queries against a disposable endpoint (requires tinysparql):
FILESCOPE_TEST_INDEX=1 GIO_USE_VFS=local dbus-run-session -- cargo test indexed_query_integration -- --ignored --test-threads=1
# Real thumbnailers and GIO cache pickup (requires glycin, gst-video-thumbnailer, ffmpeg):
thumbnail_test_cache=$(mktemp -d /tmp/filescope-thumbnail-real-XXXXXX)
XDG_CACHE_HOME="$thumbnail_test_cache" GIO_USE_VFS=local cargo test installed_thumbnailers_publish_valid_cache -- --ignored --test-threads=1
```

### Capturing a screenshot

Set `FILESCOPE_SHOT` to render the window to a PNG in-process and exit — handy on
systems where the compositor blocks normal screenshots. `FILESCOPE_SHOT_VIEW`
(`grid` | `list` | `columns` | `computer`) picks the view, and `FILESCOPE_DEMO=1` swaps in
synthetic drives so nothing real is captured:

```sh
FILESCOPE_SHOT=/tmp/grid.png FILESCOPE_SHOT_VIEW=grid FILESCOPE_DEMO=1 \
  cargo run -- /path/to/a/demo/folder
```

## License

filescope is free software, licensed under the **GNU General Public License
v3.0 or later** (`GPL-3.0-or-later`). See [`LICENSE`](LICENSE) for the full text.

Copyright (C) 2026 filescope contributors
