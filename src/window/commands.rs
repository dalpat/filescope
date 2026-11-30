// Things you do to the selection: open, copy, move, rename, trash, archives.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use crate::{archive, fileops, format, ops, preview, undo};

/// Search rows carry their real file; folder rows can use the listing directory.
pub(super) fn file_from_info(info: &gio::FileInfo, directory: Option<&gio::File>) -> Option<gio::File> {
    info.attribute_object("standard::file").and_downcast::<gio::File>()
        .or_else(|| directory.map(|dir| dir.child(info.name())))
}


pub(super) fn selected(tab: &Rc<super::Tab>) -> Vec<(gio::File, gio::FileInfo)> {
    if super::navigation::batch_busy(tab) || super::location_access(tab) == super::LocationAccess::Unavailable {
        return Vec::new();
    }
    let Some(dir) = tab.current_dir() else { return Vec::new() };
    let selection = super::visible_selection(tab);
    let bitset = selection.selection();
    let mut out = Vec::new();
    for i in 0..bitset.size() {
        let pos = bitset.nth(i as u32);
        if let Some(obj) = selection.item(pos) {
            let info = obj.downcast::<gio::FileInfo>().unwrap();
            let directory = if tab.search.active.get() { None } else { Some(&dir) };
            if let Some(file) = file_from_info(&info, directory) { out.push((file, info)); }
        }
    }
    out
}

pub(super) fn activate(app: &Rc<super::App>, tab: &Rc<super::Tab>, position: u32) {
    if super::navigation::batch_busy(tab) || super::location_access(tab) == super::LocationAccess::Unavailable { return; }
    let Some(item) = super::visible_selection(tab).item(position) else { return };
    let info = item.downcast::<gio::FileInfo>().unwrap();
    let Some(dir) = tab.current_dir() else { return };
    let directory = if tab.search.active.get() { None } else { Some(&dir) };
    let Some(child) = file_from_info(&info, directory) else { return; };
    if info.file_type() == gio::FileType::Directory {
        super::navigation::navigate(app, tab, child);
    } else if super::location_access(tab) != super::LocationAccess::Checking {
        launch(app, &child);
    }
}

pub(super) fn open_containing_folder(app: &Rc<super::App>) {
    let tab = super::navigation::active_tab(app);
    let items = selected(&tab);
    let [(file, info)] = items.as_slice() else { return; };
    let Some(parent) = file.parent() else { return; };
    let name = info.name().to_string_lossy().into_owned();
    super::navigation::navigate(app, &tab, parent);
    super::navigation::select_names(&tab, &[name], || {});
}

pub(super) fn open_selected(app: &Rc<super::App>) {
    let tab = super::navigation::active_tab(app);
    let items = selected(&tab);
    if let [(file, info)] = items.as_slice()
        && info.file_type() == gio::FileType::Directory
    {
        super::navigation::navigate(app, &tab, file.clone());
        return;
    }
    for (file, info) in items {
        if info.file_type() != gio::FileType::Directory && super::location_access(&tab) != super::LocationAccess::Checking {
            launch(app, &file);
        }
    }
}

/// "Open With…": let the user pick which application opens the selected file.
/// Uses the platform app chooser (via `FileLauncher::always_ask`), so it lists
/// every app that handles the type plus an "Other Application…" escape hatch.
pub(super) fn open_with(app: &Rc<super::App>) {
    let tab = super::navigation::active_tab(app);
    if super::location_access(&tab) == super::LocationAccess::Checking { return; }
    let items = selected(&tab);
    let [(file, info)] = items.as_slice() else {
        return;
    };
    if info.file_type() == gio::FileType::Directory {
        return; // "Open With" is only meaningful for files.
    }
    let launcher = gtk::FileLauncher::new(Some(file));
    launcher.set_always_ask(true);
    let app = app.clone();
    launcher.launch(Some(&app.window.clone()), gio::Cancellable::NONE, move |res| {
        if let Err(err) = res {
            // Dismissing the chooser isn't an error worth a super::toast.
            if !err.matches(gtk::DialogError::Dismissed) {
                super::toast(&app, &format!("Couldn't open: {err}"));
            }
        }
    });
}

/// Space toggles a preview of the single selected file. Sushi gets it when
/// installed; otherwise the in-app window opens.
pub(super) fn toggle_preview(app: &Rc<super::App>) {
    // Closing emits close-request, whose callback borrows preview again.
    let existing = app.preview.borrow_mut().take();
    if let Some(win) = existing {
        win.close();
        return;
    }
    let tab = super::navigation::active_tab(app);
    if super::location_access(&tab) == super::LocationAccess::Checking { return; }
    let items = selected(&tab);
    let [(file, info)] = items.as_slice() else { return };
    if info.file_type() == gio::FileType::Directory {
        return;
    }
    let file = file.clone();
    let fallback = file.clone();
    let info = info.clone();
    let app_cb = app.clone();
    preview::show_sushi(&app.window, &file, move |opened| {
        if opened || app_cb.preview.borrow().is_some() {
            return;
        }
        let win = preview::show(&app_cb.window, &fallback, &info);
        {
            let app_cb = app_cb.clone();
            win.connect_close_request(move |_| {
                *app_cb.preview.borrow_mut() = None;
                glib::Propagation::Proceed
            });
        }
        *app_cb.preview.borrow_mut() = Some(win);
    });
}

pub(super) fn launch(app: &Rc<super::App>, file: &gio::File) {
    // GTK's recent list, tagged with this app, so This PC can show what we opened.
    gtk::RecentManager::default().add_item(&file.uri());
    // A default handler opens the file directly. The chooser is only for a type
    // nothing is registered to handle. FileLauncher asks every time on its own.
    let content_type = file
        .query_info("standard::content-type", gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE)
        .ok()
        .and_then(|info| info.content_type().map(|kind| kind.to_string()));
    if let Some(kind) = content_type.as_deref()
        && let Some(handler) = gio::AppInfo::default_for_type(kind, false)
    {
        if let Err(err) = handler.launch(&[file.clone()], None::<&gio::AppLaunchContext>) {
            super::toast(app, &format!("Couldn't open: {err}"));
        }
        return;
    }
    let launcher = gtk::FileLauncher::new(Some(file));
    launcher.set_always_ask(true);
    let app = app.clone();
    launcher.launch(Some(&app.window.clone()), gio::Cancellable::NONE, move |res| {
        if let Err(err) = res {
            if !err.matches(gtk::DialogError::Dismissed) {
                super::toast(&app, &format!("Couldn't open: {err}"));
            }
        }
    });
}

/// Open a terminal in the active tab's folder (Ctrl+.). Only meaningful for a
/// real on-disk directory (not the "This PC" view).
pub(super) fn open_terminal(app: &Rc<super::App>) {
    let tab = super::navigation::active_tab(app);
    if super::location_access(&tab) != super::LocationAccess::Local { return; }
    let Some(dir) = tab.current_dir().and_then(|f| f.path()) else { return };
    let app = Rc::downgrade(app);
    glib::spawn_future_local(async move {
        let result = gio::spawn_blocking(move || {
            std::fs::canonicalize(&dir)?;
            Ok::<_, std::io::Error>(open_terminal_at(&dir))
        }).await;
        let Some(app) = app.upgrade() else { return; };
        match result {
            Ok(Ok(false)) => super::toast(&app, "No terminal emulator found"),
            Ok(Err(error)) => super::toast(&app, &error.to_string()),
            _ => {},
        }
    });
}

/// Spawn a terminal emulator opening `dir`. Honours `$TERMINAL` first, then tries
/// the common emulators, returning whether one launched.
///
/// The directory is passed via each terminal's own flag rather than relying on
/// the spawned process's working directory: modern terminals (ptyxis, GNOME
/// Console, gnome-terminal) are single-instance/D-Bus-activated, so a bare
/// re-launch just raises the running instance and ignores the inherited cwd —
/// the flag is what makes them open a new window in the right folder.
pub(super) fn open_terminal_at(dir: &Path) -> bool {
    // Specific terminals (with correct flags) are tried before the generic
    // `x-terminal-emulator`, which may itself resolve to one of them.
    let mut bins: Vec<String> = Vec::new();
    if let Ok(term) = std::env::var("TERMINAL")
        && !term.is_empty()
    {
        bins.push(term);
    }
    bins.extend(
        [
            "ptyxis",
            "kgx", // GNOME Console
            "gnome-terminal",
            "konsole",
            "xfce4-terminal",
            "tilix",
            "kitty",
            "alacritty",
            "wezterm",
            "foot",
            "xterm",
            "x-terminal-emulator",
        ]
        .into_iter()
        .map(str::to_string),
    );
    bins.into_iter().any(|bin| {
        std::process::Command::new(&bin)
            .args(terminal_args(&bin, dir.as_os_str()))
            .current_dir(dir)
            .spawn()
            .is_ok()
    })
}

/// The arguments that make `bin` open a new window in `dir`. Unknown terminals
/// get none and fall back to the inherited working directory.
pub(super) fn terminal_args(bin: &str, dir: &std::ffi::OsStr) -> Vec<std::ffi::OsString> {
    let name = Path::new(bin).file_name().and_then(|s| s.to_str()).unwrap_or(bin);
    let d = dir.to_os_string();
    match name {
        // ptyxis needs an explicit new window; -d supplies its directory.
        "ptyxis" => vec!["--new-window".into(), "-d".into(), d],
        "konsole" => vec!["--workdir".into(), d],
        "kitty" => vec!["--directory".into(), d],
        "wezterm" => vec!["start".into(), "--cwd".into(), d],
        "gnome-terminal" | "kgx" | "gnome-console" | "xfce4-terminal" | "tilix" | "alacritty"
        | "foot" => vec!["--working-directory".into(), d],
        _ => Vec::new(),
    }
}

/// Put the selection on the **system** clipboard (so it pastes into other apps
/// too), tagged copy or cut.
pub(super) fn set_clipboard(app: &Rc<super::App>, cut: bool) {
    let files: Vec<gio::File> = selected(&super::navigation::active_tab(app)).into_iter().map(|(f, _)| f).collect();
    if files.is_empty() {
        return;
    }
    let n = files.len();
    let uris: Vec<String> = files.iter().map(|f| f.uri().to_string()).collect();

    // GNOME copy/cut format: "<action>\n<uri>\n<uri>…".
    let gnome = format!("{}\n{}", if cut { "cut" } else { "copy" }, uris.join("\n"));
    let gnome_p = gdk::ContentProvider::for_bytes(super::GNOME_COPIED, &glib::Bytes::from(gnome.as_bytes()));
    // Generic URI list, CRLF-separated.
    let uri_list = format!("{}\r\n", uris.join("\r\n"));
    let uri_p = gdk::ContentProvider::for_bytes(super::URI_LIST, &glib::Bytes::from(uri_list.as_bytes()));

    let union = gdk::ContentProvider::new_union(&[gnome_p, uri_p]);
    let _ = app.window.clipboard().set_content(Some(&union));
    super::update_chrome(app);
    super::toast(app, &format!("{} {n} item{}", if cut { "Cut" } else { "Copied" }, super::plural(n)));
}

/// Copy plain paths, one per line, for the selection or the current folder.
pub(super) fn copy_path(app: &Rc<super::App>, current_folder: bool) {
    let tab = super::navigation::active_tab(app);
    let files: Vec<gio::File> = if current_folder {
        tab.current_dir().into_iter().collect()
    } else {
        selected(&tab).into_iter().map(|(file, _)| file).collect()
    };
    let paths: Vec<String> = files.iter().map(|file| {
        file.path().and_then(|path| path.to_str().map(str::to_owned))
            .unwrap_or_else(|| file.uri().to_string())
    }).collect();
    if paths.is_empty() { return; }
    app.window.clipboard().set_text(&paths.join("\n"));
    super::update_chrome(app);
    super::toast(app, &format!("Copied {} path{}", paths.len(), super::plural(paths.len())));
}

/// Read file URIs (and the cut/copy intent) currently on the clipboard, then
/// invoke `done`. Reads GNOME's format if present (for the intent), else the URI
/// list. Everything is async — the clipboard read never blocks the UI.
pub(super) fn read_clipboard_files(clipboard: &gdk::Clipboard, done: impl Fn(bool, Vec<PathBuf>) + 'static) {
    clipboard.read_async(
        &[super::GNOME_COPIED, super::URI_LIST],
        glib::Priority::DEFAULT,
        gio::Cancellable::NONE,
        move |res| {
            let Ok((stream, mime)) = res else { return };
            stream.read_bytes_async(
                1 << 16,
                glib::Priority::DEFAULT,
                gio::Cancellable::NONE,
                move |bytes| {
                    let Ok(bytes) = bytes else { return };
                    let text = String::from_utf8_lossy(&bytes);
                    let (cut, uris) = parse_clipboard(mime.as_str(), &text);
                    let paths: Vec<PathBuf> =
                        uris.iter().filter_map(|u| gio::File::for_uri(u).path()).collect();
                    done(cut, paths);
                },
            );
        },
    );
}

/// Parse clipboard text into (is_cut, uris) for the GNOME copy/cut format or a
/// plain URI list.
pub(super) fn parse_clipboard(mime: &str, text: &str) -> (bool, Vec<String>) {
    if mime == super::GNOME_COPIED {
        let mut lines = text.lines();
        let cut = lines.next().map(|a| a.trim() == "cut").unwrap_or(false);
        let uris = lines.filter(|l| !l.trim().is_empty()).map(str::to_string).collect();
        (cut, uris)
    } else {
        let uris = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_string)
            .collect();
        (false, uris)
    }
}

/// Set a stateful window action's state (used to seed the UI from saved settings).
pub(super) fn set_action_state(app: &Rc<super::App>, name: &str, value: &glib::Variant) {
    if let Some(action) = app.window.lookup_action(name)
        && let Ok(action) = action.downcast::<gio::SimpleAction>()
    {
        action.set_state(value);
    }
}

/// Run an external tool in the background with a progress row (pulsing, since
/// these tools don't report progress) and a Cancel button. `done` runs on the
/// main loop with whether it succeeded.
pub(super) fn run_tool(
    app: &Rc<super::App>,
    title: &str,
    argv: Vec<std::ffi::OsString>,
    cwd: &Path,
    done: impl Fn(&Rc<super::App>, bool) + 'static,
) {
    let label = gtk::Label::builder()
        .xalign(0.0)
        .label(title)
        .ellipsize(gtk::pango::EllipsizeMode::Middle)
        .build();
    label.add_css_class("caption");
    let bar = gtk::ProgressBar::builder().hexpand(true).valign(gtk::Align::Center).build();
    let stop = crate::icon::flat_button("process-stop-symbolic", "Cancel");
    let bar_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    bar_row.append(&bar);
    bar_row.append(&stop);
    let row = gtk::Box::new(gtk::Orientation::Vertical, 2);
    row.append(&label);
    row.append(&bar_row);
    app.progress_box.append(&row);
    app.progress_revealer.set_reveal_child(true);

    // These tools give no progress, so show activity rather than a fake number.
    let running = Rc::new(Cell::new(true));
    {
        let bar = bar.clone();
        let running = running.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            if !running.get() {
                return glib::ControlFlow::Break;
            }
            bar.pulse();
            glib::ControlFlow::Continue
        });
    }

    let work = super::BackgroundWork::new(app);
    let refs: Vec<&std::ffi::OsStr> = argv.iter().map(|s| s.as_os_str()).collect();
    let launcher = gio::SubprocessLauncher::new(gio::SubprocessFlags::NONE);
    launcher.set_cwd(cwd);
    let process = match launcher.spawn(&refs) {
        Ok(process) => process,
        Err(err) => {
            running.set(false);
            app.progress_box.remove(&row);
            super::toast(app, &format!("Couldn't start: {err}"));
            return;
        }
    };
    {
        let process = process.clone();
        stop.connect_clicked(move |_| process.force_exit());
    }

    let app = app.clone();
    process.wait_check_async(gio::Cancellable::NONE, move |res| {
        let _work = work;
        running.set(false);
        app.progress_box.remove(&row);
        if app.progress_box.first_child().is_none() {
            app.progress_revealer.set_reveal_child(false);
        }
        for tab in app.tabs.borrow().iter() {
            super::navigation::refresh(tab);
        }
        done(&app, res.is_ok());
    });
}

/// Extract each selected archive into a new folder named after it.
pub(super) fn extract_selected(app: &Rc<super::App>) {
    let tab = super::navigation::active_tab(app);
    if super::location_access(&tab) != super::LocationAccess::Local { return; }
    let Some(dir) = tab.current_dir().and_then(|f| f.path()) else { return };
    let mut paths: Vec<_> = selected(&tab).iter().filter_map(|(file, _)| file.path()).collect();
    paths.push(dir.clone());
    with_local_paths(app, &tab, paths, move |app, tab| {
    for (file, info) in selected(tab) {
        let name = info.display_name().to_string();
        let Some(format) = archive::Format::from_name(&name) else { continue };
        let Some(path) = file.path() else { continue };
        if !super::has_binary(format.tool()) {
            super::toast(app, &format!("Extracting this needs “{}” — install it first.", format.tool()));
            continue;
        }
        // Extract into its own folder, so an archive never litters the folder.
        let dest = fileops::unique_destination(&dir, &archive::base_name(&name));
        if let Err(err) = std::fs::create_dir(&dest) {
            super::toast(app, &format!("Couldn't create a folder to extract into: {err}"));
            continue;
        }
        let into = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        run_tool(
            app,
            &format!("Extracting {name}…"),
            format.extract_argv(&path, &dest),
            &dir,
            move |app, ok| {
                if ok {
                    super::toast(app, &format!("Extracted to “{into}”"));
                } else {
                    // Nothing usable came out; don't leave an empty folder behind.
                    super::toast(app, "Couldn't extract the archive");
                }
            },
        );
    }
    });
}

/// Ask for a name and format, then compress the selection into the current folder.
pub(super) fn compress_selected(app: &Rc<super::App>) {
    let tab = super::navigation::active_tab(app);
    if super::location_access(&tab) != super::LocationAccess::Local { return; }
    let Some(dir) = tab.current_dir().and_then(|f| f.path()) else { return };
    let items: Vec<String> =
        selected(&tab).iter().map(|(_, i)| i.name().to_string_lossy().into_owned()).collect();
    if items.is_empty() {
        return;
    }
    let mut paths: Vec<_> = selected(&tab).iter().filter_map(|(file, _)| file.path()).collect();
    paths.push(dir.clone());
    with_local_paths(app, &tab, paths, move |app, tab| {

    let entry = gtk::Entry::builder()
        .text(archive::default_archive_name(&items))
        .activates_default(true)
        .build();
    let formats = gtk::DropDown::from_strings(&[".zip", ".tar.gz", ".tar.xz"]);
    let box_ = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    box_.append(&entry);
    box_.append(&formats);

    let dialog = adw::AlertDialog::new(
        Some("Compress"),
        Some(&format!("Create an archive of {} item{}.", items.len(), super::plural(items.len()))),
    );
    dialog.set_extra_child(Some(&box_));
    dialog.add_responses(&[("cancel", "Cancel"), ("create", "Create")]);
    dialog.set_response_appearance("create", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("create"));
    dialog.set_close_response("cancel");

    let checked_paths: Vec<_> = items.iter().map(|name| dir.join(name)).chain(std::iter::once(dir.clone())).collect();
    let tab = Rc::downgrade(tab);
    let app = app.clone();
    dialog.choose(&app.window.clone(), gio::Cancellable::NONE, move |resp| {
        if resp != "create" {
            return;
        }
        let Some(tab) = tab.upgrade() else { return; };
        with_local_paths(&app, &tab, checked_paths, move |app, _| {
        let format = match formats.selected() {
            1 => archive::Compress::TarGz,
            2 => archive::Compress::TarXz,
            _ => archive::Compress::Zip,
        };
        let stem = entry.text().to_string();
        if stem.is_empty() || stem.contains('/') {
            super::toast(&app, "Invalid name");
            return;
        }
        if !super::has_binary(format.tool()) {
            super::toast(&app, &format!("This needs “{}” — install it first.", format.tool()));
            return;
        }
        let output = fileops::unique_destination(&dir, &format!("{stem}{}", format.extension()));
        let name = output.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // Pack relative to the folder, so the archive holds plain names.
        let relative = PathBuf::from(&name);
        run_tool(
            &app,
            &format!("Compressing to {name}…"),
            format.argv(&relative, &items),
            &dir,
            move |app, ok| {
                if ok {
                    super::toast(app, &format!("Created “{name}”"));
                } else {
                    super::toast(app, "Couldn't create the archive");
                }
            },
        );
        });
    });
    });
}

/// Record a new reversible action. Doing something new invalidates the redo side.
pub(super) fn push_undo(app: &Rc<super::App>, action: undo::Action) {
    if history_is_local(&action) { app.undo_stack.borrow_mut().push(action); }
    app.redo_stack.borrow_mut().clear();
    app.history_generation.set(app.history_generation.get().wrapping_add(1));
    super::update_chrome(app);
}

pub(super) fn history_is_local(action: &undo::Action) -> bool {
    history_targets_match(action, |path| path.is_absolute())
}

fn history_targets_match(action: &undo::Action, local: impl Fn(&Path) -> bool) -> bool {
    match action {
        undo::Action::Move { pairs } | undo::Action::Copy { pairs } => pairs.iter().all(|(from, to)| local(from) && local(to)),
        undo::Action::Rename { from, to } => local(from) && local(to),
        undo::Action::NewFolder { path } => local(path),
        undo::Action::BatchRename { pending } => pending.iter().all(|request| local(&request.from) && local(&request.to)),
        undo::Action::Trash { originals } => originals.iter().all(|path| local(path)),
    }
}

#[derive(Clone, Copy)]
struct HistoryScope { generation: u64, undo_index: usize, redo_index: usize }

fn with_local_history(app: &Rc<super::App>, undoing: bool, apply: fn(&Rc<super::App>, undo::Action, HistoryScope)) {
    if app.history_busy.get() { return; }
    let stack = if undoing { &app.undo_stack } else { &app.redo_stack };
    let action = stack.borrow_mut().pop();
    let Some(action) = action else {
        super::toast(app, if undoing { "Nothing to undo" } else { "Nothing to redo" });
        return;
    };
    if !history_is_local(&action) { stack.borrow_mut().push(action); return; }
    let scope = HistoryScope {
        generation: app.history_generation.get(),
        undo_index: app.undo_stack.borrow().len(),
        redo_index: app.redo_stack.borrow().len(),
    };
    app.history_busy.set(true);
    super::update_chrome(app);
    let work = super::BackgroundWork::new(app);
    let app = Rc::downgrade(app);
    glib::spawn_future_local(async move {
        let inspected = action.clone();
        let result = gio::spawn_blocking(move || {
            if matches!(&inspected, undo::Action::Trash { .. }) && !crate::trash::home_trash_available() {
                return Err("Trash access is unavailable. Restore the app's host Trash permission, then reopen Filescope; no files were changed.");
            }
            Ok(())
        }).await;
        let _work = work;
        let Some(app) = app.upgrade() else { return; };
        app.history_busy.set(false);
        let stack = if undoing { &app.undo_stack } else { &app.redo_stack };
        let index = if undoing { scope.undo_index } else { scope.redo_index };
        let error = match result {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(error),
            Err(_) => Some("The history check stopped; no files were changed."),
        };
        if error.is_none() {
            apply(&app, action, scope);
        } else {
            if undoing || app.history_generation.get() == scope.generation {
                let mut stack = stack.borrow_mut();
                let index = index.min(stack.len());
                stack.insert(index, action);
            }
            super::toast(&app, error.unwrap());
        }
        super::update_chrome(&app);
    });
}

/// Reverse the most recent action.
pub(super) fn undo(app: &Rc<super::App>) {
    with_local_history(app, true, |app, action, scope| {
    let what = action.describe();
    let ok = match &action {
        // Put each entry back where it came from (newest first).
        undo::Action::Move { pairs } => {
            pairs.iter().rev().all(|(from, to)| undo::move_exact(to, from).is_ok())
        }
        // The copies are removed; the sources were never touched.
        undo::Action::Copy { pairs } => {
            let created: Vec<PathBuf> = pairs.iter().map(|(_, dst)| dst.clone()).collect();
            start_job(app, ops::Kind::Delete, created, PathBuf::new(), false);
            true
        }
        undo::Action::BatchRename { pending } => { batch_history(app, pending, true, scope); return; }
        undo::Action::Rename { from, to } => {
            let ok = undo::move_exact(to, from).is_ok();
            if ok { super::navigation::renamed(app, &super::navigation::active_tab(app), to, from); }
            ok
        },
        undo::Action::NewFolder { path } => undo::undo_new_folder(path).is_ok(),
        undo::Action::Trash { originals } => {
            originals.iter().all(|p| undo::restore_from_trash(p))
        }
    };
    if app.history_generation.get() == scope.generation { app.redo_stack.borrow_mut().push(action); }
    refresh_all(app);
    if ok {
        super::toast(app, &format!("Undid {what}"));
    } else {
        super::toast(app, &format!("Couldn't fully undo the {what}"));
    }
    });
}

/// Re-apply the most recently undone action.
pub(super) fn redo(app: &Rc<super::App>) {
    with_local_history(app, false, |app, action, scope| {
    let what = action.describe();
    let ok = match &action {
        undo::Action::Move { pairs } => {
            pairs.iter().all(|(from, to)| undo::move_exact(from, to).is_ok())
        }
        // Re-copy each source back into the folder it was copied to.
        undo::Action::Copy { pairs } => {
            for (src, dst) in pairs {
                if let Some(dir) = dst.parent() {
                    start_job(app, ops::Kind::Copy, vec![src.clone()], dir.to_path_buf(), false);
                }
            }
            true
        }
        undo::Action::BatchRename { pending } => { batch_history(app, pending, false, scope); return; }
        undo::Action::Rename { from, to } => {
            let ok = undo::move_exact(from, to).is_ok();
            if ok { super::navigation::renamed(app, &super::navigation::active_tab(app), from, to); }
            ok
        },
        undo::Action::NewFolder { path } => std::fs::create_dir(path).is_ok(),
        undo::Action::Trash { originals } => originals
            .iter()
            .all(|p| gio::File::for_path(p).trash(gio::Cancellable::NONE).is_ok()),
    };
    app.undo_stack.borrow_mut().push(action);
    refresh_all(app);
    if ok {
        super::toast(app, &format!("Redid {what}"));
    } else {
        super::toast(app, &format!("Couldn't fully redo the {what}"));
    }
    });
}

/// Failed history requests stay on their original stack for a later retry.
fn batch_history(app: &Rc<super::App>, pending: &[crate::batch_rename::Rename], undoing: bool, scope: HistoryScope) {
    let HistoryScope { generation, undo_index, redo_index } = scope;
    let pending = pending.to_vec();
    let hold = super::navigation::BatchRename::new(app, &pending);
    app.history_busy.set(true);
    super::update_chrome(app);
    super::toast(app, if undoing { "Undoing batch rename…" } else { "Redoing batch rename…" });
    let app = app.clone();
    glib::spawn_future_local(async move {
        let requests = pending.clone();
        let result = gio::spawn_blocking(move || crate::batch_rename::run(&requests)).await;
        hold.finish(&app, result.as_ref().ok());
        let unchanged = app.history_generation.get() == generation;
        let (origin, opposite, origin_index, opposite_index) = if undoing {
            (&app.undo_stack, &app.redo_stack, undo_index, redo_index)
        } else {
            (&app.redo_stack, &app.undo_stack, redo_index, undo_index)
        };
        let (retry, inverse) = match &result {
            Ok(outcome) => (
                outcome.failed.iter().map(|(request, _)| request.clone()).collect(),
                outcome.undo.clone(),
            ),
            Err(_) => (pending, Vec::new()),
        };
        // Keep this operation before actions completed while it was running,
        // and never revive Redo after a new action has cleared it.
        if !retry.is_empty() && (undoing || unchanged) {
            let mut stack = origin.borrow_mut();
            let index = origin_index.min(stack.len());
            stack.insert(index, undo::Action::BatchRename { pending: retry });
        }
        if !inverse.is_empty() && (!undoing || unchanged) {
            let mut stack = opposite.borrow_mut();
            let index = opposite_index.min(stack.len());
            stack.insert(index, undo::Action::BatchRename { pending: inverse });
        }
        app.history_busy.set(false);
        refresh_all(&app);
        match result {
            Ok(outcome) => super::batch_rename::report(&app, &outcome, if undoing { "Restored" } else { "Renamed" }),
            Err(_) => super::toast(&app, "Couldn't finish batch history; check the files before retrying"),
        }
    });
}

/// Reload every tab and refresh the chrome (after an undo/redo touches the disk).
pub(super) fn refresh_all(app: &Rc<super::App>) {
    for tab in app.tabs.borrow().iter() {
        super::navigation::refresh(tab);
        if tab.view_stack.visible_child_name().as_deref() == Some("trash") {
            super::places::show_trash(app, tab);
        }
    }
    super::update_chrome(app);
}

/// Launch a background copy/move/delete job: spawn the worker thread, show a
/// progress row, and pump its events on the main loop (updating the bar, popping
/// conflict dialogs, refreshing when done).
///
/// `record` pushes the result onto the undo stack; undo/redo pass `false` so
/// their own jobs don't re-enter the history.
pub(super) fn start_job(app: &Rc<super::App>, kind: ops::Kind, sources: Vec<PathBuf>, dest: PathBuf, record: bool) {
    super::transfers::start(app, kind, sources, dest, record);
}

pub(super) fn paste(app: &Rc<super::App>) {
    let tab = super::navigation::active_tab(app);
    if super::location_access(&tab) == super::LocationAccess::Unavailable || tab.search.active.get() { return; }
    let Some(dir) = tab.current_dir().and_then(|f| f.path()) else { return };
    let clipboard = app.window.clipboard();
    let app = app.clone();
    read_clipboard_files(&clipboard, move |cut, sources| {
        if sources.is_empty() {
            return;
        }
        start_job(&app, if cut { ops::Kind::Move } else { ops::Kind::Copy }, sources, dir.clone(), true);
        // A cut is consumed once pasted (matching Nautilus).
        if cut {
            let _ = app.window.clipboard().set_content(gdk::ContentProvider::NONE);
        }
    });
}

pub(super) fn trash_selected(app: &Rc<super::App>) {
    let tab = super::navigation::active_tab(app);
    if super::location_access(&tab) != super::LocationAccess::Local { return; }
    let items = selected(&tab);
    if items.is_empty() {
        return;
    }
    let paths: Vec<_> = items.iter().filter_map(|(file, _)| file.path()).collect();
    let removal = super::navigation::RemovalSelection::capture(app, &paths);
    let work = super::BackgroundWork::new(app);
    let app = Rc::downgrade(app);
    let tab = Rc::downgrade(&tab);
    glib::spawn_future_local(async move {
        let result = gio::spawn_blocking(move || {
            if !crate::trash::home_trash_available() {
                return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,
                    "Trash access is unavailable. Restore the app's host Trash permission, then reopen Filescope. No files were moved."));
            }
            let mut trashed = Vec::new();
            let mut failed = 0;
            for path in paths {
                if gio::File::for_path(&path).trash(gio::Cancellable::NONE).is_ok() { trashed.push(path); }
                else { failed += 1; }
            }
            Ok((trashed, failed))
        }).await;
        let _work = work;
        let Some(app) = app.upgrade() else { return; };
        match result {
            Ok(Ok((trashed, failed))) => {
                let ok = trashed.len();
                if !trashed.is_empty() { push_undo(&app, undo::Action::Trash { originals: trashed }); }
                if let Some(tab) = tab.upgrade() { super::navigation::refresh(&tab); }
                if let Some(removal) = removal { removal.finish(&app); }
                super::toast(&app, &format!("Moved {ok} item{} to Trash{}", super::plural(ok),
                    if failed > 0 { format!("; {failed} failed") } else { String::new() }));
            }
            Ok(Err(error)) => super::toast(&app, &error.to_string()),
            Err(_) => super::toast(&app, "The Trash worker stopped; check the files before retrying"),
        }
    });
}

pub(super) fn delete_selected(app: &Rc<super::App>) {
    let tab = super::navigation::active_tab(app);
    let items = selected(&tab);
    if items.is_empty() {
        return;
    }
    let n = items.len();
    let sources: Vec<PathBuf> = items.iter().filter_map(|(file, _)| file.path()).collect();
    let dialog = adw::AlertDialog::new(
        Some(&format!("Permanently delete {n} item{}?", super::plural(n))),
        Some("This cannot be undone."),
    );
    dialog.add_responses(&[("cancel", "Cancel"), ("delete", "Delete")]);
    dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    let app = app.clone();
    dialog.choose(&app.window.clone(), gio::Cancellable::NONE, move |resp| {
        if resp != "delete" {
            return;
        }
        start_job(&app, ops::Kind::Delete, sources, PathBuf::new(), false);
    });
}

/// Rename the selection: in place on the item itself, falling back to a dialog
/// when the row isn't on screen to host the editor.
pub(super) fn rename_selected(app: &Rc<super::App>) {
    let tab = super::navigation::active_tab(app);
    if matches!(tab.view_stack.visible_child_name().as_deref(), Some("trash" | "computer")) { return; }
    let items = selected(&tab);
    if items.len() as u64 != super::visible_selection(&tab).selection().size() {
        super::toast(app, "Couldn't resolve every selected file");
        return;
    }
    if items.len() > 1 {
        if super::location_access(&tab) != super::LocationAccess::Local {
            super::toast(app, "Wait for the folder to finish opening");
            return;
        }
        let Some(paths) = items.iter().map(|(file, _)| file.path()).collect::<Option<Vec<_>>>() else {
            super::toast(app, "Batch rename requires local files");
            return;
        };
        super::batch_rename::show(app, paths);
        return;
    }
    if super::view::start_inline_rename(app, &tab) {
        return;
    }
    rename_with_dialog(app);
}

pub(super) fn rename_with_dialog(app: &Rc<super::App>) {
    let tab = super::navigation::active_tab(app);
    let items = selected(&tab);
    let [(file, info)] = items.as_slice() else {
        return;
    };
    let file = file.clone();
    let old = info.display_name().to_string();
    let entry =
        gtk::Entry::builder().text(info.display_name().as_str()).activates_default(true).build();
    let dialog = adw::AlertDialog::new(Some("Rename"), None);
    dialog.set_extra_child(Some(&entry));
    dialog.add_responses(&[("cancel", "Cancel"), ("rename", "Rename")]);
    dialog.set_response_appearance("rename", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("rename"));
    dialog.set_close_response("cancel");
    let generation = tab.navigation_generation.get();
    let weak_app = Rc::downgrade(app);
    let weak_tab = Rc::downgrade(&tab);
    dialog.choose(&app.window, gio::Cancellable::NONE, move |resp| {
        if resp != "rename" {
            return;
        }
        let (Some(app), Some(tab)) = (weak_app.upgrade(), weak_tab.upgrade()) else { return; };
        if tab.navigation_generation.get() != generation { return; }
        let name = entry.text().to_string();
        if name != old { rename_file(&app, &tab, &file, &name); }
    });
}

/// Rename I/O stays off GTK.
pub(super) fn rename_file(app: &Rc<super::App>, tab: &Rc<super::Tab>, file: &gio::File, name: &str) {
    if super::location_access(tab) == super::LocationAccess::Unavailable
        || !app.tabs.borrow().iter().any(|open| Rc::ptr_eq(open, tab)) { return; }
    if name.is_empty() || matches!(name, "." | "..") || name.contains(['/', '\0']) {
        super::toast(app, "Invalid name");
        return;
    }
    let Some(from) = file.path() else { return; };
    let Some(parent) = from.parent() else { return; };
    let to = parent.join(name);
    if from == to { return; }
    let name = name.to_owned();
    let generation = tab.navigation_generation.get();
    let intended = super::navigation::selected_uris(&super::visible_selection(tab));
    let work = super::BackgroundWork::new(app);
    let app = Rc::downgrade(app);
    let tab = Rc::downgrade(tab);
    glib::spawn_future_local(async move {
        let result = gio::spawn_blocking(move || {
            fileops::rename(&from, &name)?;
            Ok::<_, std::io::Error>((from, to))
        }).await;
        let _work = work;
        let Some(app) = app.upgrade() else { return; };
        match result {
            Ok(Ok((from, to))) => {
                let original = gio::File::for_path(&from).uri();
                let renamed = gio::File::for_path(&to).uri();
                let mapped: std::collections::HashSet<_> = intended.iter().map(|uri|
                    if *uri == original { renamed.clone() } else { uri.clone() }).collect();
                let origin = tab.upgrade();
                let choose = origin.as_ref().is_some_and(|tab| {
                    let current = super::navigation::selected_uris(&super::visible_selection(tab));
                    tab.navigation_generation.get() == generation && !tab.search.active.get()
                        && (current == intended || current == mapped)
                        && Rc::ptr_eq(&super::navigation::active_tab(&app), tab)
                });
                super::navigation::renamed_paths(&app, &from, &to);
                if choose && let Some(tab) = origin && let Some(name) = to.file_name().and_then(|name| name.to_str()) {
                    let weak_app = Rc::downgrade(&app);
                    let weak_tab = Rc::downgrade(&tab);
                    let focus_app = weak_app.clone();
                    let focus_tab = weak_tab.clone();
                    super::navigation::select_names_if(&tab, &[name.to_owned()], move || {
                        weak_app.upgrade().zip(weak_tab.upgrade()).is_some_and(|(app, tab)|
                            tab.navigation_generation.get() == generation
                                && Rc::ptr_eq(&super::navigation::active_tab(&app), &tab))
                    }, move || {
                        if let (Some(app), Some(tab)) = (focus_app.upgrade(), focus_tab.upgrade()) {
                            super::navigation::focus_selection(&app, &tab);
                        }
                    });
                }
                push_undo(&app, undo::Action::Rename { from, to });
            }
            Ok(Err(error)) => super::toast(&app, &format!("Couldn't rename: {error}")),
            Err(_) => super::toast(&app, "The rename worker stopped; check the files before retrying"),
        }
    });
}

pub(super) fn new_folder(app: &Rc<super::App>) {
    let tab = super::navigation::active_tab(app);
    if super::location_access(&tab) == super::LocationAccess::Unavailable { return; }
    // This PC and Trash are not directories. The listing underneath may still be one.
    let Some(super::Place::Folder(file)) = super::navigation::here(&tab) else { return };
    let Some(dir) = file.path() else { return };
    let generation = tab.navigation_generation.get();
    let intended = super::navigation::selected_uris(&super::visible_selection(&tab));
    let initial_focus = gtk::prelude::RootExt::focus(&app.window).map(|widget| widget.downgrade());
    let work = super::BackgroundWork::new(app);
    let app = Rc::downgrade(app);
    let tab = Rc::downgrade(&tab);
    glib::spawn_future_local(async move {
        let result = gio::spawn_blocking(move || {
            let name = fileops::new_folder_name(&dir);
            let path = fileops::make_dir(&dir, &name)?;
            Ok::<_, std::io::Error>((path, name))
        }).await;
        let _work = work;
        let Some(app) = app.upgrade() else { return; };
        match result {
          Ok(Ok((path, name))) => {
            push_undo(&app, undo::Action::NewFolder { path });
            let Some(tab) = tab.upgrade() else { return; };
            if tab.navigation_generation.get() != generation
                || !app.tabs.borrow().iter().any(|open| Rc::ptr_eq(open, &tab)) { return; }
            super::navigation::refresh(&tab);
            if super::navigation::selected_uris(&super::visible_selection(&tab)) != intended { return; }
            let editing = Rc::downgrade(&tab);
            let editing_app = Rc::downgrade(&app);
            let guard_tab = editing.clone();
            let guard_app = editing_app.clone();
            super::navigation::select_names_if(&tab, &[name], move || {
                let (Some(app), Some(tab)) = (guard_app.upgrade(), guard_tab.upgrade()) else { return false; };
                let focus = gtk::prelude::RootExt::focus(&app.window);
                Rc::ptr_eq(&super::navigation::active_tab(&app), &tab)
                    && !(super::view::focus_is_text_input(app.window.upcast_ref())
                        && focus != initial_focus.as_ref().and_then(|w| w.upgrade()))
            }, move || {
                if let (Some(app), Some(tab)) = (editing_app.upgrade(), editing.upgrade()) {
                    edit_when_loaded(app, tab);
                }
            });
          }
          Ok(Err(error)) => super::toast(&app, &format!("Couldn't create folder: {error}")),
          Err(_) => super::toast(&app, "The folder worker stopped; check the location before retrying"),
        }
    });
}

/// The listing arrives in batches. Edit only after it has finished, so a later
/// batch does not rebuild the row and close the editor.
fn edit_when_loaded(app: Rc<super::App>, tab: Rc<super::Tab>) {
    let generation = tab.navigation_generation.get();
    let intended = super::navigation::selected_uris(&super::visible_selection(&tab));
    let source = tab.current_source();
    if !source.is_loading() {
        open_name_editor(app, tab);
        return;
    }
    let handler = Rc::new(Cell::new(None));
    let handler_in_signal = handler.clone();
    let app_in_signal = Rc::downgrade(&app);
    let tab_in_signal = Rc::downgrade(&tab);
    let id = source.connect_loading_notify(move |list| {
        if list.is_loading() {
            return;
        }
        if let Some(id) = handler_in_signal.take() {
            list.disconnect(id);
        }
        if let (Some(app), Some(tab)) = (app_in_signal.upgrade(), tab_in_signal.upgrade()) {
            if edit_request_is_current(&app, &tab, generation, &intended) { open_name_editor(app, tab); }
        }
    });
    handler.set(Some(id));
    if !source.is_loading() {
        if let Some(id) = handler.take() {
            source.disconnect(id);
        }
        open_name_editor(app, tab);
    }
}

fn edit_request_is_current(app: &Rc<super::App>, tab: &Rc<super::Tab>, generation: u64, intended: &std::collections::HashSet<glib::GString>) -> bool {
    tab.navigation_generation.get() == generation
        && Rc::ptr_eq(&super::navigation::active_tab(app), tab)
        && super::navigation::selected_uris(&super::visible_selection(tab)) == *intended
        && !(gtk::prelude::RootExt::focus(&app.window).is_some_and(|w| w.is_mapped())
            && super::view::focus_is_text_input(app.window.upcast_ref()))
}

/// Scroll the selected row on screen, then open its name editor. One retry
/// covers the row that was not drawn yet.
fn open_name_editor(app: Rc<super::App>, tab: Rc<super::Tab>) {
    let generation = tab.navigation_generation.get();
    let intended = super::navigation::selected_uris(&super::visible_selection(&tab));
    let bitset = super::visible_selection(&tab).selection();
    if bitset.size() == 1 {
        let pos = bitset.nth(0);
        let flags = gtk::ListScrollFlags::NONE;
        if tab.view_stack.visible_child_name().as_deref() == Some("columns") {
            if let Some(view) = tab.columns.view() { view.scroll_to(pos, None, flags, None); }
        } else if app.view_mode.get() == super::ViewMode::List {
            tab.column_view.scroll_to(pos, None, flags, None);
        } else {
            tab.grid_view.scroll_to(pos, flags, None);
        }
    }
    let app = app.clone();
    let tab = tab.clone();
    glib::idle_add_local_once(move || {
        if !edit_request_is_current(&app, &tab, generation, &intended) { return; }
        if super::view::start_inline_rename(&app, &tab) {
            return;
        }
        let app = app.clone();
        let tab = tab.clone();
        glib::idle_add_local_once(move || {
            if !edit_request_is_current(&app, &tab, generation, &intended) { return; }
            super::view::start_inline_rename(&app, &tab);
        });
    });
}

/// A proper Properties dialog: an identity header (icon, name, kind) over
/// grouped rows for size/location, timestamps, and ownership/permissions — the
/// values selectable for copying. Folder sizes are computed off the UI thread.
pub(super) fn show_properties(app: &Rc<super::App>) {
    let tab = super::navigation::active_tab(app);
    let items = selected(&tab);
    let [(file, info)] = items.as_slice() else {
        return;
    };
    let file = file.clone();
    let fallback = info.clone();
    let generation = tab.navigation_generation.get();
    let intended = super::navigation::selected_uris(&super::visible_selection(&tab));
    let app = Rc::downgrade(app);
    let tab = Rc::downgrade(&tab);
    glib::spawn_future_local(async move {
        let full = file.query_info_future(
            "standard::*,time::*,unix::*,owner::*",
            gio::FileQueryInfoFlags::NONE,
            glib::Priority::DEFAULT,
        ).await.unwrap_or(fallback);
        let (Some(app), Some(tab)) = (app.upgrade(), tab.upgrade()) else { return; };
        if !app.window.is_visible() || tab.navigation_generation.get() != generation
            || !matches!(super::location_access(&tab), super::LocationAccess::Local)
            || super::navigation::selected_uris(&super::visible_selection(&tab)) != intended { return; }
        properties_dialog(&app, &file, &full);
    });
}

pub(super) fn properties_dialog(app: &Rc<super::App>, file: &gio::File, info: &gio::FileInfo) {
    let name = info.display_name().to_string();
    let is_dir = info.file_type() == gio::FileType::Directory;
    let kind = if is_dir {
        "Folder".to_string()
    } else {
        info.content_type()
            .map(|ct| gio::content_type_get_description(&ct).to_string())
            .unwrap_or_else(|| "File".to_string())
    };
    let location = file
        .parent()
        .and_then(|p| p.path())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();

    // Identity header.
    let image = gtk::Image::builder().pixel_size(48).build();
    if let Some(icon) = info.icon() {
        let display = gtk::prelude::WidgetExt::display(&app.window);
        crate::icon::show(&image, &display, &icon, 48, app.window.scale_factor());
    }
    let title = gtk::Label::builder()
        .label(&name)
        .wrap(true)
        .justify(gtk::Justification::Center)
        .build();
    title.add_css_class("title-2");
    let subtitle = gtk::Label::builder().label(&kind).build();
    subtitle.add_css_class("dim-label");
    let head = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
    head.set_halign(gtk::Align::Center);
    head.append(&image);
    head.append(&title);
    head.append(&subtitle);

    // General.
    let general = adw::PreferencesGroup::new();
    general.add(&prop_row("Type", &kind));
    let size_row = prop_row("Size", "");
    general.add(&size_row);
    general.add(&prop_row("Location", &location));
    if is_dir {
        size_row.set_subtitle("Calculating…");
        if let Some(path) = file.path() {
            let size_row = size_row.downgrade();
            glib::spawn_future_local(async move {
                let (bytes, count) =
                    gio::spawn_blocking(move || fileops::dir_size(&path)).await.unwrap_or((0, 0));
                let Some(size_row) = size_row.upgrade() else { return; };
                size_row.set_subtitle(&format!(
                    "{} — {count} item{}",
                    format::human_size(bytes),
                    super::plural(count as usize)
                ));
            });
        }
    } else {
        let bytes = info.size().max(0) as u64;
        size_row.set_subtitle(&format!("{} ({bytes} bytes)", format::human_size(bytes)));
    }

    // Timestamps.
    let time = adw::PreferencesGroup::new();
    time.set_title("Timestamps");
    if let Some(dt) = info.modification_date_time() {
        time.add(&prop_row("Modified", &format::modified(&dt)));
    }
    for (label, attr) in [("Accessed", "time::access"), ("Created", "time::created")] {
        let secs = info.attribute_uint64(attr);
        if secs > 0
            && let Ok(dt) = glib::DateTime::from_unix_local(secs as i64)
        {
            time.add(&prop_row(label, &format::modified(&dt)));
        }
    }

    // Ownership & permissions.
    let perms = adw::PreferencesGroup::new();
    perms.set_title("Permissions");
    if let Some(owner) = info.attribute_string("owner::user") {
        perms.add(&prop_row("Owner", &owner));
    }
    if let Some(group) = info.attribute_string("owner::group") {
        perms.add(&prop_row("Group", &group));
    }
    let mode = info.attribute_uint32("unix::mode");
    let access = prop_row("Access", &super::permission_string(mode));
    perms.add(&access);
    if !is_dir && mode != 0 {
        let row = adw::ActionRow::builder().title("Allow executing file as a program").build();
        let switch = gtk::Switch::builder()
            .active(mode & 0o100 != 0)
            .valign(gtk::Align::Center)
            .build();
        row.add_suffix(&switch);
        row.set_activatable_widget(Some(&switch));
        let file = file.clone();
        let app_switch = app.clone();
        switch.connect_state_set(move |_, on| {
            let current = file
                .query_info("unix::mode", gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE)
                .map(|info| info.attribute_uint32("unix::mode"))
                .unwrap_or(mode);
            let next = if on { current | 0o100 } else { current & !0o100 };
            match file.set_attribute_uint32(
                "unix::mode",
                next,
                gio::FileQueryInfoFlags::NONE,
                None::<&gio::Cancellable>,
            ) {
                Ok(()) => {
                    access.set_subtitle(&super::permission_string(next));
                    glib::Propagation::Proceed
                }
                Err(err) => {
                    super::toast(&app_switch, &format!("Couldn't change permissions: {err}"));
                    glib::Propagation::Stop
                }
            }
        });
        perms.add(&row);
    }

    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).build();
    content.set_margin_top(18);
    content.set_margin_bottom(18);
    content.set_margin_start(18);
    content.set_margin_end(18);
    content.append(&head);
    content.append(&general);
    content.append(&time);
    content.append(&perms);
    let scroller = gtk::ScrolledWindow::builder().vexpand(true).child(&content).build();

    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&scroller));
    let dialog =
        adw::Dialog::builder().title("Properties").content_width(460).content_height(620).build();
    dialog.set_child(Some(&view));
    dialog.present(Some(&app.window));
}

/// One labelled, copy-selectable row in the Properties dialog.
pub(super) fn prop_row(title: &str, value: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).subtitle(value).build();
    row.set_subtitle_selectable(true);
    row
}

#[cfg(test)]
mod search_path_tests {
    use super::*;

    #[test]
    fn same_named_search_results_keep_their_real_parents() {
        let scope = gio::File::for_path("/home/user");
        for parent in ["one", "two"] {
            let real = scope.child(parent).child("report.txt");
            let info = gio::FileInfo::new();
            info.set_name("report.txt");
            info.set_attribute_object("standard::file", &real);
            assert_eq!(file_from_info(&info, Some(&scope)), Some(real.clone()));
            assert_eq!(file_from_info(&info, None), Some(real));
        }
        let normal = gio::FileInfo::new();
        normal.set_name("report.txt");
        assert!(file_from_info(&normal, Some(&scope)).unwrap().equal(&scope.child("report.txt")));
        assert!(file_from_info(&normal, None).is_none());
    }
}

pub(super) fn with_local_paths(app: &Rc<super::App>, tab: &Rc<super::Tab>, paths: Vec<PathBuf>, action: impl FnOnce(&Rc<super::App>, &Rc<super::Tab>) + 'static) {
    let generation = tab.navigation_generation.get();
    let selected = super::navigation::selected_uris(&super::visible_selection(tab));
    let work = super::BackgroundWork::inspection(app);
    let weak_app = Rc::downgrade(app); let weak_tab = Rc::downgrade(tab);
    glib::spawn_future_local(async move {
        let local = gio::spawn_blocking(move || paths.iter().all(|path| std::fs::symlink_metadata(path).is_ok())).await;
        let _work = work;
        let (Some(app), Some(tab)) = (weak_app.upgrade(), weak_tab.upgrade()) else { return; };
        if tab.navigation_generation.get() != generation || !app.window.is_visible()
            || !Rc::ptr_eq(&super::navigation::active_tab(&app), &tab)
            || super::navigation::selected_uris(&super::visible_selection(&tab)) != selected
        { return; }
        if matches!(local, Ok(true)) { action(&app, &tab); }
        else { super::toast(&app, "The selected files or folder are no longer available"); }
    });
}
