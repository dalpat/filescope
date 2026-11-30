# Changelog

## [0.9.0] - 2026-11-30

### Added

- Terminal selection Copy and Paste through the menu and Ctrl+Shift+C / Ctrl+Shift+V.
- Confirmation before closing with active terminal commands or file operations. Ctrl+W
  closes the last tab's window, and Ctrl+Q closes the window. The focused terminal
  retains its shell shortcuts.
- System Information in the This PC preview, including OS, RAM, root storage, and
  compositor details when available.
- YAML, TOML, INI, CONF, and CFG text previews. Markdown and HTML show passive
  headings, paragraphs, lists, and code. Markdown also renders checklists,
  tables, bold text, and inline code. Code previews use GtkSourceView 5 for
  syntax highlighting when that runtime is installed and fall back to plain text.
- A folder context menu on empty views, Ctrl+I and Alt+Enter for selection
  Properties, and a repository link in About Filescope.

### Changed

- Grid names wrap to three lines and preserve the ending when truncated.
- Column and preview dividers use a thin line with a wider resize area.

### Fixed

- The sidebar retains its device subscriptions so USB volume events refresh it.
- Columns keeps the active file list in view when the preview opens or resizes.
- Ctrl+A selects the filename during inline rename. Wrapped terminal URLs retain
  their query parameters when opened.

### Known issue

- A terminal integration test still fails on a quoted local path with spaces and
  Japanese characters. This failure is accepted for 0.9.0.

Native packages and Flatpak remain planned for 0.10.0.

## [0.8.1] - 2026-11-18

### Fixed

- Cards in This PC stay in their sections when Drives is expanded on GTK 4.16.
  [Issue #1](https://github.com/dalpat/filescope/issues/1)

## [0.8.0] - 2026-11-13

Everyday navigation, file-picker improvements and safer transfers. The release
keeps the existing x86_64 tarball; native packages and Flatpak move to 0.9.0.
See the [release notes](https://github.com/dalpat/filescope/releases/tag/v0.8.0)
for the supported scope, known issues and validation limits.

### Added

- Reopen closed tabs with Ctrl+Shift+T and optionally restore tab locations on
  startup. Restored tabs do not resume terminal sessions or operations.
- Shared asynchronous path completion in the main location entry and picker.
- Inline Ctrl+L editing in a compact navigation header. Breadcrumbs share the
  header with Back/Forward and Search; sorting and zoom live in View options.
  The sidebar collapses in narrow windows.
- Picker Back/Forward/Up, per-application remembered folders, favorites, folder
  search, previews, and a multi-folder file-selection basket.
- Save filename feedback with explicit extension suggestions, preserving raw
  filenames, caller filters/choices, and SaveFiles names.
- Transfer measurements, pending/cancelled/failed outcomes, per-item details and
  retry for eligible failed selections without repeating completed transfers.

### Fixed

- Compress accepts dangling symlink entries, and local file URI schemes are
  case-insensitive.

- External `trash://` and `trash:///` launches route to Trash, including primary
  process forwarding and FileManager1 activation.
- Missing recent files no longer leave blank layout positions in This PC; the
  This PC sidebar entry has its own group between places and devices.
- Transfer conflict/copy waits cannot remove a replaced source or discard the
  source after the copied destination or a descendant changes.
- Copies preserve raw names and private partial-file permissions, reject special
  files safely, and cannot replace an ancestor containing their own source.
- Picker Save rechecks both existing and previously missing destinations after
  asynchronous access checks, so newly created files require a fresh decision.
- Managed-location aliases retain capability restrictions and cannot silently
  fall back to an unmounted local backing directory.

### Support and known issues

- Wayland desktops only; X11 is outside this release's support scope.
- A terminal-link integration test fails for a quoted path containing spaces
  and Japanese characters. The cause is unconfirmed and the issue is accepted
  for now.
- Manual desktop and tarball install/upgrade acceptance remain deferred. GTK
  integration checks ran on Broadway and do not establish native Wayland acceptance.

## [0.7.0] - 2026-10-29

Column browsing, batch rename, optional Open/Save dialogs, and verified updates.

### Added
- **Columns view** with resizable columns, keyboard navigation, and file actions
  tied to the focused column. View choice is remembered across launches.
- **Batch rename** for multiple selections with live previews, numbering,
  literal find/replace, extension preservation, and grouped Undo/Redo.
  Invalid names, occupied destinations, and changed files are checked before
  renaming; partial failures remain retryable.
- **Optional Open/Save dialogs** through the FileChooser portal. Enable
  **Use Filescope for Open/Save Dialogs** from the main menu; changes apply
  without a logout and disabling restores the previous chooser. Compatible
  applications can select files or folders and save with overwrite confirmation.
- **In-app update checks** with release notes and installation approval.
  Downloads are verified before replacing registered per-user installations;
  restart waits for transfers, background jobs, and retained terminal shells.
- **Copy Path** in file and folder context menus, including background-folder
  paths and multiple selected files.

### Changed
- **Trash** uses the shared grid/list appearance, zoom, and rectangle selection.
  Restore acts on selected entries and preserves the identity of duplicate names.
- **Terminal interactions** support Ctrl+click and context-menu actions on
  paths and web links, including quoted and Unicode filenames. File paths open
  in the owning tab without changing the shell's working directory.
- **Preview pane** has a draggable divider and optional text wrapping.
  Each tab retains its preview width; images reload at a suitable resolution.

### Fixed
- Rename, batch rename, and Undo/Redo preserve open descendants, column paths,
  search scopes, and newer navigation or selection, including symlinked paths.
- Directory updates refresh rendered metadata without discarding inline edits
  or retaining closed views.
- Closed-window background work still blocks update restart; late conflict
  dialogs cancel safely instead of leaving their workers waiting.
- Failed Trash restores retain their source and metadata. Partial copies keep
  private permissions, and unsupported special files are rejected safely.
- Terminal shutdown releases shells, including sessions still starting or
  ignoring normal shutdown signals.

### Installation
- Published **0.6.0 builds need the new tarball installer once** to gain in-app
  updates and optional file-picker registration. Installing does not enable the
  picker; choose it from the menu when wanted.
- Runtime requirements: **glibc 2.39+, GTK 4.16+, libadwaita 1.5+, and VTE GTK4
  0.70+**. `curl` is required for in-app update downloads.
- The release remains an x86_64 Linux tarball. Network/cloud drives and
  deb/rpm/Flatpak distribution are deferred to 0.8.0.

## [0.6.0] - 2026-10-21

Indexed search, a preview pane, and a terminal inside each tab.

### Added
- **GNOME Overview search** with ranked results, file-type icons, readable
  locations, and a working “more” action. **Ctrl+F** searches the current folder
  and its indexed descendants; load more results without the Overview limit.
  A bounded fallback remains available when the index cannot be used.
- **Preview pane** with image/text previews and file properties, including
  properties alongside image previews.
- **Terminal pane** per tab, toggled with Ctrl+Backtick. Hiding it retains the
  shell and its working directory; closing the tab terminates the session.
- **Missing thumbnails** generated through installed desktop thumbnailers,
  with validated cache entries, cancellation, and process timeouts.

### Changed
- **New Folder** creates and selects the folder immediately, with inline name
  editing and numeric suffixes for existing names. Rename and creation can be
  undone separately; creation undo preserves files added afterward.
- **Zoom** resizes existing grid/list cells without resetting selection or
  scrolling. Names grow with icons, and icons reload at the requested resolution.
- **Shared theme icons** refresh visible consumers, including empty states,
  when the theme changes.
- **Status bar** uses concise item and selection information.

### Fixed
- Closed tabs release retained view callbacks and terminal resources, including
  shells still starting or ignoring the normal shutdown signal.
- Shell exit status stays visible, and an unset Ptyxis profile uses fallback colors.
- Empty or invalid inline names report an error without adding an undo action.
- Search supports symlinked scopes, keeps real paths for duplicate names, and
  disables folder sorting while results are ordered by relevance.

### Installation
- The terminal pane requires the **VTE GTK4 runtime** (`libvte-2.91-gtk4-0`
  on Debian/Ubuntu). Source builds also need `libvte-2.91-gtk4-dev`.
- GNOME search registration is installed system-wide and may request
  administrator authentication; the app itself remains installed per user.

## [0.5.0] - 2026-10-13

A home page for the computer, and a folder of photos no longer decodes every
original just to show an icon.

### Added
- **This PC** — quick access, drives with free space, and recent files. Back
  from a folder opened there returns to This PC, and the sidebar highlights it.
- **Rubber-band selection** — drag empty space to select a rectangle of files.
- **Execute permission** in Properties, for a file that can be a program.

### Changed
- **Zoom** (Ctrl+wheel, or the header buttons) resizes the icon and the name
  together, including This PC and Trash. Trash uses the same grid and list as a
  folder.
- **Double-click** opens the default app. The chooser appears only when none is
  set.
- **Thumbnails** use the small picture already in the thumbnail cache. The
  original file is left alone, so a photo folder stays idle.

## [0.4.0] - 2026-10-13

Other apps can open a folder here, Space uses Sushi when it is installed, and
the right-click menu behaves like Files.

### Added
- **Default file manager** — turn it on from the menu. A second launch opens
  that folder in a new tab. "Show in folder" from other apps then opens
  filescope. Turning it off hands folders back to Files.
- **Sushi preview** — Space opens GNOME Sushi when it is installed, and the
  built-in preview when it is not.
- **Reorder bookmarks** — drag a bookmark to a new place. The remove button
  stays hidden until you hover the row.

### Changed
- **Hidden files** are faded, and they sort after normal files and folders.
- **Right-click** selects the item under the pointer. The menu lists only what
  applies to a file, a folder, or empty space, and a short menu no longer
  scrolls.

## [0.3.0] - 2026-07-16

Trust and polish: nothing you do is a one-way door any more — undo it, or fish it
back out of the Trash — plus archives, in-place renaming, and a filescope that
remembers how you left it.

### Fixed
- **Space and Backspace couldn't be typed while renaming** (and would have hit
  search and the path bar too). Space previewed and Backspace navigated up
  instead of reaching the text field: they were window accelerators, which GTK
  dispatches *before* the focused widget. Space / Backspace / Delete / Enter are
  no longer global — they act on the file view only when it has focus, so entries
  get them first. A test now rejects any bare (unmodified, non-function) key in
  the accelerator table.

### Added
- **Archives** — right-click → **Extract Here** unpacks `.zip`, `.tar`(`.gz`/
  `.bz2`/`.xz`/`.zst`), `.tgz`, `.7z` and `.rar` into a new folder named after the
  archive (never littering the current one), and **Compress…** packs the
  selection into a `.zip`, `.tar.gz` or `.tar.xz`. Both run in the background with
  a progress row and Cancel, and say so plainly if the needed tool
  (`unzip`/`7z`/`unrar`…) isn't installed.
- **Inline rename** — `F2` now edits the name on the item itself (in both grid
  and list) instead of opening a dialog. The stem is pre-selected so typing
  replaces the name but keeps the extension; folders and dotfiles select the
  whole name. Enter commits, Escape cancels, clicking away cancels. Falls back to
  the dialog if the row isn't on screen to host the editor.
- **Trash view** — a Trash entry in the sidebar listing everything you've
  deleted, with where it came from and when. **Restore** puts an item back at its
  original path (or beside it, if something has since taken the name — it never
  clobbers), and **Empty Trash** clears it for good. Implemented against the
  freedesktop trash spec, including percent-decoded original paths.
- **Preferences persist** — view mode, zoom, sort column/direction, show-hidden,
  and the window size/maximised state are saved to
  `~/.config/filescope/settings` and restored on launch. Unknown or malformed
  entries fall back to defaults rather than losing the file.
- **Undo / redo** (`Ctrl+Z` / `Ctrl+Shift+Z`, also in the right-click menu) for
  moves, copies, renames, new folders, and trashing (restored out of the Trash).
  The background engine reports the exact paths it acted on, so undo puts things
  back where they came from rather than guessing. Permanent deletes and entries
  you chose to *Replace* are deliberately not recorded — they can't be restored.

## [0.2.0] - 2026-07-14

Big update focused on making file operations robust and drag-and-drop feel
native.

### Added
- **Background file operations** — copy, move, and delete now run on a worker
  thread with a live **progress bar** and **Cancel**, so the window never
  freezes on a big transfer. Chunked copies keep a 4 GB file's bar moving and
  stay cancellable mid-file. Name clashes raise a **conflict dialog** — Replace /
  Skip / Keep Both, with *apply to all*.
- **Real system clipboard** — Copy / Cut / Paste use the desktop clipboard
  (`x-special/gnome-copied-files` + `text/uri-list`), so you can copy in
  filescope and paste in Files/Nautilus and vice-versa.
- **Nautilus-style drag & drop** — drag a selection onto a **folder to drop it
  inside** (the folder highlights as you hover), onto empty space for the current
  folder, or into another tab or app. **Moves within the same filesystem, copies
  across** — hold **Ctrl** to force copy or **Shift** to force move.
- **Open Terminal Here** (`Ctrl+.`, plus the right-click and primary menus) —
  opens the current folder in your terminal.
- **Empty-folder placeholder** — a clear "This Folder Is Empty" state instead of
  a blank pane.
- Screenshots (grid, list, and the This PC drive overview) in the README.

### Fixed
- **Open Terminal** now opens a new window even for single-instance /
  D-Bus-activated terminals (ptyxis, GNOME Console, gnome-terminal), which
  previously just raised the existing window and ignored the folder.

## [0.1.0] - 2026-07-02

Initial release. Tabbed browsing; grid and list views with zoom and image
thumbnails; a places / bookmarks / devices sidebar; a Windows-Explorer-style
**This PC** drive overview with capacity bars and **mount / unmount** (NTFS via
`ntfs-3g`); **Space** to preview (Quick Look); copy / cut / paste, rename, new
folder, trash, delete, properties, open and open-with; hidden-files toggle;
sortable columns; and native GNOME theming (icon theme + light/dark + accent).
