// The folder grid and list: icons, columns, keyboard, drag-and-drop, inline rename.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use crate::{fileops, format, ops};

#[cfg(test)]
#[path = "properties_shortcut_tests.rs"]
mod properties_shortcut_tests;

/// Name size follows the icon, the way a folder zoom does in Explorer.
fn name_font(icon_px: i32) -> gtk::pango::AttrList {
    let divisor = if icon_px < super::ZOOM_MIN { 2.0 } else { 6.0 };
    let points = (icon_px as f32 / divisor).clamp(11.0, 18.0);
    let mut desc = gtk::pango::FontDescription::new();
    desc.set_size((points * gtk::pango::SCALE as f32).round() as i32);
    let attrs = gtk::pango::AttrList::new();
    attrs.insert(gtk::pango::AttrFontDesc::new(&desc));
    attrs
}

/// List-view icon size derived from the grid zoom.
pub(super) fn list_icon(grid_size: i32) -> i32 {
    (grid_size / 3).clamp(22, 32)
}

/// What a zoom change does to the visible page. Grid and list resize the icons
/// already on screen. There is no rebuild.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum ZoomWork {
    None,
    Resize(i32),
    Tiles,
}

/// Character width of a grid name at this icon size. List names do not use it.
pub(super) fn grid_name_chars(icon_px: i32) -> (i32, i32) {
    ((icon_px / 8).max(6), (icon_px / 6).max(8))
}

pub(super) fn zoom_work(showing: Option<&str>, stamped: i32, zoom: i32) -> ZoomWork {
    match showing {
        Some("computer") => ZoomWork::Tiles,
        Some("list") if stamped != zoom => ZoomWork::Resize(list_icon(zoom)),
        Some("grid") if stamped != zoom => ZoomWork::Resize(zoom),
        _ => ZoomWork::None,
    }
}

/// Set the icon size and the name font on widgets already built for this view.
pub(super) fn resize_names(root: &gtk::Widget, icon_px: i32) {
    let font = name_font(icon_px);
    resize_widget(root, icon_px, &font);
}

fn resize_widget(widget: &gtk::Widget, icon_px: i32, font: &gtk::pango::AttrList) {
    if let Some(image) = widget.downcast_ref::<gtk::Image>() {
        image.set_pixel_size(icon_px);
        if let Some(info) = unsafe { image.data::<gio::FileInfo>("fs-file-info") } {
            let info = unsafe { info.as_ref() }.clone();
            set_themed_icon(image, &info);
            if icon_px >= 32 {
                set_thumbnail(image, &info, icon_px);
            } else {
                // A pending large thumbnail must not replace the small list icon.
                crate::thumbnails::arm(image);
            }
        }
    }
    if let Some(label) = widget.downcast_ref::<gtk::Label>()
        && label.has_css_class("fs-name")
    {
        label.set_attributes(Some(font));
        if label.has_css_class("fs-grid-name") {
            let (width, max) = grid_name_chars(icon_px);
            label.set_width_chars(width);
            label.set_max_width_chars(max);
        }
    }
    let mut child = widget.first_child();
    while let Some(next) = child {
        resize_widget(&next, icon_px, font);
        child = next.next_sibling();
    }
}
pub(super) fn attach_context_menu(app: &Rc<super::App>, widget: &impl IsA<gtk::Widget>) {
    widget.connect_unmap(|view| unsafe {
        if let Some(popover) = view.steal_data::<gtk::PopoverMenu>("fs-context-menu") { popover.unparent(); }
    });
    let gesture = gtk::GestureClick::new();
    gesture.set_button(gtk::gdk::BUTTON_SECONDARY);
    let app = Rc::downgrade(app);
    let view = widget.as_ref().downgrade();
    gesture.connect_pressed(move |g, _, x, y| {
        let (Some(app), Some(view)) = (app.upgrade(), view.upgrade()) else { return; };
        g.set_state(gtk::EventSequenceState::Claimed);
        let tab = super::navigation::active_tab(&app);
        super::columns::focus_widget(&app, &tab, &view);
        let selection = super::visible_selection(&tab);
        let on_item = if let Some(pos) = position_at(&view, x, y) {
            // Right-click an unselected row: act on that row, not the previous selection.
            // Right-click one of several selected rows: keep the whole selection.
            if !selection.is_selected(pos) {
                selection.select_item(pos, true);
            }
            true
        } else {
            false
        };
        super::update_chrome(&app);
        if !on_item
            && selection.n_items() == 0
            && matches!(tab.view_stack.visible_child_name().as_deref(), Some("empty" | "columns"))
        {
            super::empty_menu::show(&app, &tab, &view, x, y);
            return;
        }
        let menu = super::context_menu_for(&app, on_item);
        popup_context_menu(&view, &menu, x, y);
    });
    widget.add_controller(gesture);
}

pub(super) fn popup_context_menu(view: &gtk::Widget, menu: &gio::Menu, x: f64, y: f64) {
    // Leave the popover parented until the action runs; clean it on replacement/unmap.
    unsafe {
        if let Some(old) = view.steal_data::<gtk::PopoverMenu>("fs-context-menu") { old.unparent(); }
    }
    let popover = gtk::PopoverMenu::from_model(Some(menu));
    let focus = view.downgrade();
    popover.connect_closed(move |_| {
        if let Some(focus) = focus.upgrade() { focus.grab_focus(); }
    });
    popover.set_parent(view);
    popover.set_has_arrow(false);
    popover.set_halign(gtk::Align::Start);
    popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 0, 0)));
    unsafe { view.set_data("fs-context-menu", popover.clone()); }
    popover.popup();
}

/// Model position of the row under `(x, y)`, if the click landed on a file or folder.
fn position_at(view: &impl IsA<gtk::Widget>, x: f64, y: f64) -> Option<u32> {
    let mut widget = view.pick(x, y, gtk::PickFlags::DEFAULT)?;
    loop {
        if let Some(pos) = unsafe { widget.data::<u32>("fs-position") } {
            return Some(unsafe { *pos.as_ref() });
        }
        widget = widget.parent()?;
    }
}

// --- Drag & drop ------------------------------------------------------------

/// File view keys include preview, parent folder, deletion, and Properties.
///
/// These are deliberately **not** window accelerators. GTK dispatches accelerators
/// before the focused widget, so binding bare keys globally would steal them from
/// any text entry — you couldn't type a space or backspace while renaming or
/// searching.
///
/// The controller runs in the capture phase, before the list item's own binding.
/// That binding uses bare Space to toggle selection, so a bubble-phase handler
/// never sees the key. Text entries inside the view (inline rename) are left
/// alone; modified Space still reaches GTK so Ctrl/Shift+Space can change the
/// selection.
pub(super) fn attach_view_keys(app: &Rc<super::App>, view: &impl IsA<gtk::Widget>) {
    let key = gtk::EventControllerKey::new();
    key.set_propagation_phase(gtk::PropagationPhase::Capture);
    let app = Rc::downgrade(app);
    key.connect_key_pressed(move |controller, keyval, _, state| {
        let Some(app) = app.upgrade() else { return glib::Propagation::Proceed; };
        let typing = controller.widget().is_some_and(|widget| focus_is_text_input(&widget));
        if !claims_view_key(keyval, state, typing) {
            return glib::Propagation::Proceed;
        }
        match keyval {
            gtk::gdk::Key::space | gtk::gdk::Key::KP_Space => super::commands::toggle_preview(&app),
            gtk::gdk::Key::BackSpace => {
                let tab = super::navigation::active_tab(&app);
                super::navigation::go_up(&app, &tab);
            }
            gtk::gdk::Key::Delete | gtk::gdk::Key::KP_Delete => {
                if state.contains(gtk::gdk::ModifierType::SHIFT_MASK) {
                    super::commands::delete_selected(&app);
                } else {
                    super::commands::trash_selected(&app);
                }
            }
            gdk::Key::i | gdk::Key::I | gdk::Key::Return | gdk::Key::KP_Enter => {
                let Some(action) = app.window.lookup_action("properties").filter(|action| action.is_enabled()) else {
                    return glib::Propagation::Proceed;
                };
                action.activate(None);
            }
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    });
    view.add_controller(key);
}

/// True when keyboard focus is in a text entry inside `widget` (inline rename).
pub(super) fn focus_is_text_input(widget: &gtk::Widget) -> bool {
    let Some(focus) = widget.root().and_then(|root| root.focus()) else {
        return false;
    };
    let mut current = Some(focus);
    while let Some(w) = current {
        if w.is::<gtk::Text>() || w.is::<gtk::TextView>() || w.is::<gtk::Entry>() || w.is::<gtk::SearchEntry>() {
            return true;
        }
        current = w.parent();
    }
    false
}

/// Whether the file view should handle this key itself. Bare Space must be
/// claimed or the row toggles its selection instead of previewing.
fn claims_view_key(keyval: gdk::Key, state: gdk::ModifierType, typing: bool) -> bool {
    if typing {
        return false;
    }
    use gdk::ModifierType as Modifiers;
    let modifiers = state & (Modifiers::CONTROL_MASK | Modifiers::ALT_MASK | Modifiers::SHIFT_MASK
        | Modifiers::SUPER_MASK | Modifiers::META_MASK | Modifiers::HYPER_MASK);
    match keyval {
        gdk::Key::space | gdk::Key::KP_Space => !selection_modified(state),
        gdk::Key::BackSpace | gdk::Key::Delete | gdk::Key::KP_Delete => true,
        gdk::Key::i | gdk::Key::I => modifiers == Modifiers::CONTROL_MASK,
        gdk::Key::Return | gdk::Key::KP_Enter => modifiers == Modifiers::ALT_MASK,
        _ => false,
    }
}

fn selection_modified(state: gdk::ModifierType) -> bool {
    state.contains(gdk::ModifierType::CONTROL_MASK)
        || state.contains(gdk::ModifierType::SHIFT_MASK)
        || state.contains(gdk::ModifierType::ALT_MASK)
        || state.contains(gdk::ModifierType::SUPER_MASK)
}

/// Drag a file to move or copy it. The source sits on the item, not the view,
/// so a drag that starts on empty space is left for the view's rubber band.
///
/// GTK also starts that rubber band on an item press, which then steals the
/// file drag. Turn it off while the pointer is down on an item.
/// https://gitlab.gnome.org/GNOME/gtk/-/issues/5670
fn attach_item_drag(tab: &Rc<super::Tab>, view: &gtk::Widget, cell: &impl IsA<gtk::Widget>) {
    let source = gtk::DragSource::new();
    source.set_propagation_phase(gtk::PropagationPhase::Capture);
    source.set_actions(gdk::DragAction::COPY | gdk::DragAction::MOVE);
    let tab = Rc::downgrade(tab);
    source.connect_prepare(move |_, _, _| {
        let tab = tab.upgrade()?;
        let files: Vec<gio::File> = super::commands::selected(&tab).into_iter().map(|(f, _)| f).collect();
        if files.is_empty() {
            return None;
        }
        let uris: Vec<String> = files.iter().map(|f| f.uri().to_string()).collect();
        let bytes = glib::Bytes::from(format!("{}\r\n", uris.join("\r\n")).as_bytes());
        Some(gdk::ContentProvider::for_bytes(super::URI_LIST, &bytes))
    });
    cell.add_controller(source);

    let click = gtk::GestureClick::new();
    click.set_button(gdk::BUTTON_PRIMARY);
    click.set_propagation_phase(gtk::PropagationPhase::Bubble);
    let down = view.downgrade();
    click.connect_pressed(move |_, _, _, _| { if let Some(view) = down.upgrade() { set_rubberband(&view, false); } });
    let up = view.downgrade();
    click.connect_released(move |_, _, _, _| { if let Some(view) = up.upgrade() { set_rubberband(&view, true); } });
    let stop = view.downgrade();
    click.connect_stopped(move |_| { if let Some(view) = stop.upgrade() { set_rubberband(&view, true); } });
    cell.add_controller(click);
}

fn set_rubberband(view: &gtk::Widget, on: bool) {
    if let Some(grid) = view.downcast_ref::<gtk::GridView>() {
        grid.set_enable_rubberband(on);
    } else if let Some(column) = view.downcast_ref::<gtk::ColumnView>() {
        column.set_enable_rubberband(on);
    }
}

/// Accept files dropped onto a view. A drop onto a folder goes *into* that folder;
/// a drop on empty space goes into the current folder. The action follows the
/// drag (move within the same filesystem by default, copy across; Ctrl/Shift
/// override), and the folder under the pointer highlights while hovering.
pub(super) fn attach_drop_target(app: &Rc<super::App>, tab: &Rc<super::Tab>, view: &impl IsA<gtk::Widget>) {
    let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE);
    let highlighted: Rc<RefCell<Option<gtk::Widget>>> = Rc::new(RefCell::new(None));

    {
        let view = view.as_ref().downgrade();
        let tab = Rc::downgrade(tab);
        let hl = highlighted.clone();
        target.connect_motion(move |_, x, y| {
            let Some(view) = view.upgrade() else { return gdk::DragAction::empty(); };
            if !tab.upgrade().is_some_and(|tab| super::location_access(&tab) != super::LocationAccess::Unavailable && !tab.search.active.get()) {
                clear_drop_highlight(&hl);
                return gdk::DragAction::empty();
            }
            set_drop_highlight(&view, x, y, &hl);
            gdk::DragAction::COPY | gdk::DragAction::MOVE
        });
    }
    {
        let hl = highlighted.clone();
        target.connect_leave(move |_| clear_drop_highlight(&hl));
    }
    {
        let app = Rc::downgrade(app);
        let tab = Rc::downgrade(tab);
        let view = view.as_ref().downgrade();
        target.connect_drop(move |target, value, x, y| {
            let (Some(app), Some(tab), Some(view)) = (app.upgrade(), tab.upgrade(), view.upgrade()) else { return false; };
            if super::location_access(&tab) == super::LocationAccess::Unavailable || tab.search.active.get() { return false; }
            super::columns::focus_widget(&app, &tab, &view);
            if super::navigation::batch_busy(&tab) { return false; }
            clear_drop_highlight(&highlighted);
            let Ok(list) = value.get::<gdk::FileList>() else {
                return false;
            };
            let sources: Vec<PathBuf> = list.files().iter().filter_map(|f| f.path()).collect();
            let Some(current) = tab.current_dir().and_then(|f| f.path()) else {
                return false;
            };
            // Into the folder under the pointer, or the current folder otherwise.
            let dest = match folder_name_at(&view, x, y) {
                Some(name) => current.join(name),
                None => current,
            };
            // Skip no-op / invalid targets: an item already in `dest`, or a folder
            // dropped into itself or one of its descendants.
            let sources: Vec<PathBuf> = sources
                .into_iter()
                .filter(|s| s.parent() != Some(dest.as_path()) && *s != dest && !dest.starts_with(s))
                .collect();
            if sources.is_empty() {
                return false;
            }
            let offered = target.current_drop().map(|d| d.actions()).unwrap_or(gdk::DragAction::COPY);
            let kind = drop_kind(offered, &sources, &dest);
            super::commands::start_job(&app, kind, sources, dest, true);
            true
        });
    }
    view.add_controller(target);
}

/// Choose move vs copy for a drop the way Nautilus does: honour an explicit
/// modifier (Ctrl → copy, Shift → move, seen as a single-action offer), else move
/// when everything is on the destination's filesystem and copy when it crosses.
fn drop_kind(offered: gdk::DragAction, sources: &[PathBuf], dest: &Path) -> ops::Kind {
    let can_copy = offered.contains(gdk::DragAction::COPY);
    let can_move = offered.contains(gdk::DragAction::MOVE);
    if can_move && !can_copy {
        return ops::Kind::Move;
    }
    if can_copy && !can_move {
        return ops::Kind::Copy;
    }
    if same_filesystem(sources, dest) { ops::Kind::Move } else { ops::Kind::Copy }
}

/// Whether every source is on the same filesystem as `dest`.
fn same_filesystem(sources: &[PathBuf], dest: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(dest_dev) = std::fs::metadata(dest).map(|m| m.dev()) else {
        return false;
    };
    sources
        .iter()
        .all(|s| std::fs::symlink_metadata(s).map(|m| m.dev() == dest_dev).unwrap_or(false))
}

/// The name of the folder cell under `(x, y)` in `view`, if any.
fn folder_name_at(view: &impl IsA<gtk::Widget>, x: f64, y: f64) -> Option<String> {
    let mut widget = view.pick(x, y, gtk::PickFlags::DEFAULT)?;
    loop {
        if let Some(name) = unsafe { widget.data::<String>("fs-dir-name") } {
            let name = unsafe { name.as_ref() };
            if !name.is_empty() {
                return Some(name.clone());
            }
        }
        widget = widget.parent()?;
    }
}

/// Highlight the folder cell under `(x, y)`, un-highlighting any previous one.
fn set_drop_highlight(view: &impl IsA<gtk::Widget>, x: f64, y: f64, hl: &Rc<RefCell<Option<gtk::Widget>>>) {
    let cell = folder_cell_at(view, x, y);
    let mut current = hl.borrow_mut();
    if current.as_ref() == cell.as_ref() {
        return;
    }
    if let Some(prev) = current.take() {
        prev.remove_css_class("fs-drop");
    }
    if let Some(cell) = &cell {
        cell.add_css_class("fs-drop");
    }
    *current = cell;
}

fn clear_drop_highlight(hl: &Rc<RefCell<Option<gtk::Widget>>>) {
    if let Some(prev) = hl.borrow_mut().take() {
        prev.remove_css_class("fs-drop");
    }
}

/// Fade names that start with a dot, matching the hidden-file filter.
fn mark_hidden(widget: &impl IsA<gtk::Widget>, info: &gio::FileInfo) {
    if is_hidden_entry(info) {
        widget.add_css_class("fs-hidden");
    } else {
        widget.remove_css_class("fs-hidden");
    }
}

fn is_hidden_entry(info: &gio::FileInfo) -> bool {
    info.is_hidden() || info.name().to_string_lossy().starts_with('.')
}

/// Keep dotfiles after normal entries. This sorter is applied before the column
/// sort, so a descending name or size does not pull hidden items back to the top.
pub(super) fn with_hidden_last(column_sorter: &gtk::Sorter) -> gtk::MultiSorter {
    let grouped = gtk::CustomSorter::new(|a, b| {
        let a = a.downcast_ref::<gio::FileInfo>().unwrap();
        let b = b.downcast_ref::<gio::FileInfo>().unwrap();
        match (is_hidden_entry(a), is_hidden_entry(b)) {
            (false, true) => gtk::Ordering::Smaller,
            (true, false) => gtk::Ordering::Larger,
            _ => gtk::Ordering::Equal,
        }
    });
    let multi = gtk::MultiSorter::new();
    multi.append(grouped);
    multi.append(column_sorter.clone());
    multi
}

/// Tag a cell with the folder name it drops into (empty for non-folders, so a
/// recycled cell never keeps a stale target).
fn mark_drop_folder(cell: &impl IsA<gtk::Widget>, info: &gio::FileInfo) {
    let name = if info.file_type() == gio::FileType::Directory {
        info.name().to_string_lossy().into_owned()
    } else {
        String::new()
    };
    unsafe { cell.set_data("fs-dir-name", name) };
}

/// The folder cell widget under `(x, y)`, walking up from the picked descendant.
fn folder_cell_at(view: &impl IsA<gtk::Widget>, x: f64, y: f64) -> Option<gtk::Widget> {
    let mut widget = view.pick(x, y, gtk::PickFlags::DEFAULT)?;
    loop {
        if let Some(name) = unsafe { widget.data::<String>("fs-dir-name") }
            && !unsafe { name.as_ref() }.is_empty()
        {
            return Some(widget);
        }
        widget = widget.parent()?;
    }
}

// --- Inline rename ----------------------------------------------------------

/// Wrap a cell's name label in a stack that can flip to an entry for renaming
/// the item in place.
fn name_stack(label: &gtk::Label) -> gtk::Stack {
    let entry = gtk::Entry::builder().xalign(0.0).width_chars(6).build();
    entry.add_css_class("fs-rename");
    let stack = gtk::Stack::new();
    stack.set_hexpand(true);
    stack.add_named(label, Some("view"));
    stack.add_named(&entry, Some("edit"));
    stack
}

/// Per-bind setup for a cell's name stack: tag the cell with its row position (so
/// a rename can find this widget) and make sure a recycled cell isn't left in
/// edit mode. Returns the label to fill in.
fn tag_position(widget: &impl IsA<gtk::Widget>, position: u32) {
    unsafe { widget.set_data("fs-position", position) };
}

fn bind_name_stack(cell: &gtk::Box, position: u32) -> gtk::Label {
    tag_position(cell, position);
    let stack = find_name_stack(cell.upcast_ref::<gtk::Widget>()).expect("cell has a name stack");
    stack.set_visible_child_name("view");
    stack.child_by_name("view").and_downcast::<gtk::Label>().expect("name stack holds a label")
}

/// Depth-first search for the name stack inside a cell.
fn find_name_stack(widget: &gtk::Widget) -> Option<gtk::Stack> {
    let mut child = widget.first_child();
    while let Some(w) = child {
        if let Ok(stack) = w.clone().downcast::<gtk::Stack>() {
            return Some(stack);
        }
        if let Some(found) = find_name_stack(&w) {
            return Some(found);
        }
        child = w.next_sibling();
    }
    None
}

/// The cell widget currently showing row `position`, if it is realized.
fn cell_at_position(widget: &gtk::Widget, position: u32) -> Option<gtk::Widget> {
    let mut child = widget.first_child();
    while let Some(w) = child {
        if let Some(p) = unsafe { w.data::<u32>("fs-position") }
            && unsafe { *p.as_ref() } == position
        {
            return Some(w);
        }
        if let Some(found) = cell_at_position(&w, position) {
            return Some(found);
        }
        child = w.next_sibling();
    }
    None
}

/// Start renaming the selected item in place. Returns false when the row isn't
/// realized (e.g. scrolled out of view), so the caller can fall back to a dialog.
pub(super) fn start_inline_rename(app: &Rc<super::App>, tab: &Rc<super::Tab>) -> bool {
    if super::location_access(tab) != super::LocationAccess::Local { return false; }
    if tab.search.active.get() { return false; } // Search uses the rename dialog.
    let bitset = super::visible_selection(tab).selection();
    if bitset.size() != 1 {
        return false;
    }
    let position = bitset.nth(0);
    let Some(info) = super::visible_selection(tab).item(position).and_downcast::<gio::FileInfo>() else {
        return false;
    };
    let Some(dir) = tab.current_dir() else { return false };
    let file = dir.child(info.name());
    let name = info.display_name().to_string();
    let is_dir = info.file_type() == gio::FileType::Directory;

    // Only the visible view can host the editor.
    let view: gtk::Widget = if tab.view_stack.visible_child_name().as_deref() == Some("columns") {
        let Some(view) = tab.columns.view() else { return false; };
        view.upcast()
    } else if app.view_mode.get() == super::ViewMode::List {
        tab.column_view.clone().upcast()
    } else {
        tab.grid_view.clone().upcast()
    };
    let Some(cell) = cell_at_position(&view, position) else {
        return false;
    };
    let Some(stack) = find_name_stack(&cell) else { return false };
    let Some(entry) = stack.child_by_name("edit").and_downcast::<gtk::Entry>() else {
        return false;
    };

    entry.set_text(&name);
    let (start, end) = rename_selection_region(&name, is_dir);
    stack.set_visible_child_name("edit");
    entry.grab_focus();
    entry.select_region(start, end);

    // Wire this edit session, disconnecting when it ends so a recycled cell never
    // accumulates handlers from previous renames.
    let handlers: Rc<RefCell<Vec<glib::SignalHandlerId>>> = Rc::new(RefCell::new(Vec::new()));
    let finish = {
        let stack = stack.clone();
        let entry = entry.clone();
        let handlers = handlers.clone();
        Rc::new(move || {
            stack.set_visible_child_name("view");
            for id in handlers.borrow_mut().drain(..) {
                entry.disconnect(id);
            }
        })
    };

    // Enter commits.
    {
        let app = app.clone();
        let tab = tab.clone();
        let finish = finish.clone();
        let file = file.clone();
        let old = name.clone();
        let id = entry.connect_activate(move |entry| {
            let new = entry.text().to_string();
            finish();
            commit_inline_rename(&app, &tab, &file, &old, &new);
        });
        handlers.borrow_mut().push(id);
    }
    // Escape cancels; so does clicking away.
    {
        let finish = finish.clone();
        let key = gtk::EventControllerKey::new();
        key.connect_key_pressed(move |_, k, _, _| {
            if k == gtk::gdk::Key::Escape {
                finish();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        entry.add_controller(key);
    }
    {
        let finish = finish.clone();
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(move |_| finish());
        entry.add_controller(focus);
    }
    true
}

/// Apply an inline rename, recording it for undo.
fn commit_inline_rename(app: &Rc<super::App>, tab: &Rc<super::Tab>, file: &gio::File, old: &str, new: &str) {
    if super::location_access(tab) != super::LocationAccess::Local { return; }
    if new == old {
        return; // nothing to do
    }
    super::commands::rename_file(app, tab, file, new);
}

// GTK can retain a bound cell for the same FileInfo after metadata or sort changes.
// Refresh its contents explicitly without rebuilding the item or its editor.
#[derive(Clone, Copy)]
enum CellContent { Name, Size, Modified }
#[derive(Clone)]
struct BoundCell { info: gio::FileInfo, content: CellContent }

pub(super) fn watch_metadata(items: &gio::ListStore, root: &impl IsA<gtk::Widget>) {
    let root = root.as_ref().downgrade();
    items.connect_items_changed(move |items, position, removed, added| {
        if removed == 0 || added == 0 { return; }
        let Some(root) = root.upgrade() else { return; };
        let changed: Vec<_> = (position..position + added)
            .filter_map(|pos| items.item(pos).and_downcast::<gio::FileInfo>()).collect();
        refresh_bound_cells(&root, &changed);
    });
}

fn refresh_bound_cells(widget: &gtk::Widget, changed: &[gio::FileInfo]) {
    let bound = unsafe { widget.data::<BoundCell>("fs-bound-cell").map(|b| b.as_ref().clone()) };
    if let Some(bound) = bound && changed.contains(&bound.info) { paint_cell(widget, &bound); }
    let mut child = widget.first_child();
    while let Some(widget) = child {
        child = widget.next_sibling();
        refresh_bound_cells(&widget, changed);
    }
}

fn bind_cell(item: &gtk::ListItem, content: CellContent) {
    let widget = item.child().unwrap();
    let bound = BoundCell { info: item.item().and_downcast::<gio::FileInfo>().unwrap(), content };
    unsafe { widget.set_data("fs-bound-cell", bound.clone()); }
    paint_cell(&widget, &bound);
}

fn paint_cell(widget: &gtk::Widget, bound: &BoundCell) {
    let info = &bound.info;
    match bound.content {
        CellContent::Name => {
            let image = widget.first_child().and_downcast::<gtk::Image>().unwrap();
            let label = find_name_stack(widget).unwrap().child_by_name("view").and_downcast::<gtk::Label>().unwrap();
            unsafe { image.set_data("fs-file-info", info.clone()); }
            if info.icon().is_some() { set_themed_icon(&image, info); } else { image.clear(); }
            if image.pixel_size() >= 32 { set_thumbnail(&image, info, image.pixel_size()); }
            else { crate::thumbnails::arm(&image); }
            label.set_label(&info.display_name());
            widget.set_tooltip_text(Some(&info.display_name()));
            mark_drop_folder(widget, info);
        }
        CellContent::Size => {
            let label = widget.downcast_ref::<gtk::Label>().unwrap();
            if info.file_type() == gio::FileType::Directory {
                label.set_label("—"); label.add_css_class("dim-label");
            } else {
                label.set_label(&format::human_size(info.size().max(0) as u64)); label.remove_css_class("dim-label");
            }
        }
        CellContent::Modified => {
            let label = widget.downcast_ref::<gtk::Label>().unwrap();
            label.set_label(&info.modification_date_time().as_ref().map(format::modified).unwrap_or_default());
        }
    }
    mark_hidden(widget, info);
}

fn track_cell_positions(factory: &gtk::SignalListItemFactory) {
    factory.connect_setup(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        item.connect_position_notify(|item| {
            if let Some(child) = item.child() { tag_position(&child, item.position()); }
        });
    });
}

// --- Views ------------------------------------------------------------------

/// Rebuild `column_view`'s columns with the given leading-icon size.
pub(super) fn fill_columns(tab: Option<&Rc<super::Tab>>, column_view: &gtk::ColumnView, zoom: &Rc<Cell<i32>>) {
    while let Some(col) = column_view.columns().item(0).and_downcast::<gtk::ColumnViewColumn>() {
        column_view.remove_column(&col);
    }
    column_view.append_column(&name_column(tab, column_view, zoom));
    column_view.append_column(&size_column(tab, column_view));
    column_view.append_column(&modified_column(tab, column_view));
}

pub(super) fn name_column(tab: Option<&Rc<super::Tab>>, view: &gtk::ColumnView, zoom: &Rc<Cell<i32>>) -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    track_cell_positions(&factory);
    let tab_setup = tab.map(Rc::downgrade);
    let zoom_setup = zoom.clone();
    let zoom_bind = zoom.clone();
    let view = view.clone().upcast::<gtk::Widget>().downgrade();
    factory.connect_setup(move |_, item| {
        let Some(view) = view.upgrade() else { return; };
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let image = gtk::Image::new();
        let label =
            gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        label.add_css_class("fs-name");
        label.set_attributes(Some(&name_font(list_icon(zoom_setup.get()))));
        let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(10).build();
        row.set_valign(gtk::Align::Center);
        row.append(&image);
        row.append(&name_stack(&label));
        if let Some(tab) = tab_setup.as_ref().and_then(|tab| tab.upgrade()) { attach_item_drag(&tab, &view, &row); }
        item.set_child(Some(&row));
    });
    factory.connect_bind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let row = item.child().and_downcast::<gtk::Box>().unwrap();
        let image = row.first_child().and_downcast::<gtk::Image>().unwrap();
        let label = bind_name_stack(&row, item.position());
        let icon_px = list_icon(zoom_bind.get());
        image.set_pixel_size(icon_px);
        label.set_attributes(Some(&name_font(icon_px)));
        bind_cell(item, CellContent::Name);
    });
    let col =
        gtk::ColumnViewColumn::builder().title("Name").factory(&factory).expand(true).resizable(true).build();
    col.set_sorter(Some(&info_sorter(|a, b| {
        a.display_name().to_lowercase().cmp(&b.display_name().to_lowercase())
    })));
    col
}

fn size_column(tab: Option<&Rc<super::Tab>>, view: &gtk::ColumnView) -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    track_cell_positions(&factory);
    let tab = tab.map(Rc::downgrade);
    let view = view.clone().upcast::<gtk::Widget>().downgrade();
    factory.connect_setup(move |_, item| {
        let Some(view) = view.upgrade() else { return; };
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let label = gtk::Label::builder().xalign(1.0).build();
        label.add_css_class("numeric");
        if let Some(tab) = tab.as_ref().and_then(|tab| tab.upgrade()) { attach_item_drag(&tab, &view, &label); }
        item.set_child(Some(&label));
    });
    factory.connect_bind(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        tag_position(&item.child().unwrap(), item.position());
        bind_cell(item, CellContent::Size);
    });
    let col = gtk::ColumnViewColumn::builder().title("Size").factory(&factory).resizable(true).build();
    col.set_fixed_width(96);
    col.set_sorter(Some(&info_sorter(|a, b| a.size().cmp(&b.size()))));
    col
}

fn modified_column(tab: Option<&Rc<super::Tab>>, view: &gtk::ColumnView) -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    track_cell_positions(&factory);
    let tab = tab.map(Rc::downgrade);
    let view = view.clone().upcast::<gtk::Widget>().downgrade();
    factory.connect_setup(move |_, item| {
        let Some(view) = view.upgrade() else { return; };
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let label = gtk::Label::builder().xalign(0.0).build();
        if let Some(tab) = tab.as_ref().and_then(|tab| tab.upgrade()) { attach_item_drag(&tab, &view, &label); }
        item.set_child(Some(&label));
    });
    factory.connect_bind(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        tag_position(&item.child().unwrap(), item.position());
        bind_cell(item, CellContent::Modified);
    });
    let col =
        gtk::ColumnViewColumn::builder().title("Modified").factory(&factory).resizable(true).build();
    col.set_fixed_width(168);
    col.set_sorter(Some(&info_sorter(|a, b| {
        let key = |i: &gio::FileInfo| i.modification_date_time().map(|d| d.to_unix()).unwrap_or(0);
        key(a).cmp(&key(b))
    })));
    col
}

pub(super) fn grid_factory(tab: Option<&Rc<super::Tab>>, view: &gtk::GridView, zoom: &Rc<Cell<i32>>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    track_cell_positions(&factory);
    let tab_setup = tab.map(Rc::downgrade);
    let zoom_setup = zoom.clone();
    let zoom_bind = zoom.clone();
    let view = view.clone().upcast::<gtk::Widget>().downgrade();
    factory.connect_setup(move |_, item| {
        let Some(view) = view.upgrade() else { return; };
        let size = zoom_setup.get();
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let image = gtk::Image::builder().pixel_size(size).build();
        let label = gtk::Label::builder()
            .justify(gtk::Justification::Center)
            .wrap(true)
            // Character-level wrapping: long unbroken filenames (e.g.
            // `_OceanofPDF.com_Everyday_Ayurveda_..._Bhattacharya.pdf`, common in
            // Downloads) have no spaces to break on. With the default word wrap
            // the label's *minimum* width becomes the whole filename, which blows
            // each grid cell out to full width and collapses the grid to a single
            // column. WordChar lets it break mid-word, keeping cells narrow.
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            // Pango applies the line cap per paragraph, including literal filename line breaks.
            .single_line_mode(true)
            .lines(3)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build();
        let (width, max) = grid_name_chars(size);
        label.set_width_chars(width);
        label.set_max_width_chars(max);
        label.set_attributes(Some(&name_font(size)));
        label.add_css_class("fs-name");
        label.add_css_class("fs-grid-name");
        let cell = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        cell.set_halign(gtk::Align::Center);
        cell.append(&image);
        cell.append(&name_stack(&label));
        if let Some(tab) = tab_setup.as_ref().and_then(|tab| tab.upgrade()) { attach_item_drag(&tab, &view, &cell); }
        item.set_child(Some(&cell));
    });
    factory.connect_bind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let cell = item.child().and_downcast::<gtk::Box>().unwrap();
        let image = cell.first_child().and_downcast::<gtk::Image>().unwrap();
        let label = bind_name_stack(&cell, item.position());
        let icon_px = zoom_bind.get();
        image.set_pixel_size(icon_px);
        let (width, max) = grid_name_chars(icon_px);
        label.set_width_chars(width);
        label.set_max_width_chars(max);
        label.set_attributes(Some(&name_font(icon_px)));
        bind_cell(item, CellContent::Name);
    });
    factory
}

fn set_themed_icon(image: &gtk::Image, info: &gio::FileInfo) {
    // One shared theme paintable per mime. A photo may replace it with a thumbnail.
    let Some(icon) = info.icon() else { return };
    let size = image.pixel_size().max(16);
    let scale = image.scale_factor().max(1);
    crate::icon::show(image, &gtk::prelude::WidgetExt::display(image), &icon, size, scale);
}

/// Replace the theme icon with the cached thumbnail, when one exists.
///
/// Each request tags the reused `Image` widget with a fresh token; when the
/// decode returns we only apply it if the widget still carries that token, so a
/// recycled cell (scrolled to a different file) is never overwritten by a stale
/// thumbnail.
fn set_thumbnail(image: &gtk::Image, info: &gio::FileInfo, size: i32) {
    let token = crate::thumbnails::arm(image);
    let Some(path) = crate::icon::thumbnail_path(info) else {
        crate::thumbnails::schedule(image, info, size, token);
        return;
    };
    if let Some(texture) = crate::icon::cached_photo(&path, size) {
        image.set_paintable(Some(&texture));
        return;
    }

    let image = image.clone();
    glib::spawn_future_local(async move {
        let Some(pixels) = crate::icon::decode_limited(path.clone(), size, None).await else {
            return;
        };
        // Only apply if this widget is still showing the file we decoded for.
        let current = unsafe { image.data::<u64>("thumb-token") };
        if current.map(|p| unsafe { *p.as_ref() }) != Some(token) {
            return;
        }
        let texture = pixels.texture();
        crate::icon::store_photo(&path, size, &texture);
        image.set_paintable(Some(&texture));
    });
}

// --- Small helpers ----------------------------------------------------------

fn info_sorter<F>(cmp: F) -> gtk::CustomSorter
where
    F: Fn(&gio::FileInfo, &gio::FileInfo) -> Ordering + 'static,
{
    gtk::CustomSorter::new(move |a, b| {
        let a = a.downcast_ref::<gio::FileInfo>().unwrap();
        let b = b.downcast_ref::<gio::FileInfo>().unwrap();
        let a_dir = a.file_type() == gio::FileType::Directory;
        let b_dir = b.file_type() == gio::FileType::Directory;
        let ord = match (a_dir, b_dir) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            _ => cmp(a, b),
        };
        ord.into()
    })
}

/// The region of a name an inline rename should pre-select: just the stem for a
/// file with an extension (so typing replaces the name but keeps ".jpg"), and the
/// whole thing for folders, dotfiles, and names without an extension.
fn rename_selection_region(name: &str, is_dir: bool) -> (i32, i32) {
    if is_dir {
        return (0, -1);
    }
    let (stem, ext) = fileops::split_name(name);
    if ext.is_empty() { (0, -1) } else { (0, stem.chars().count() as i32) }
}

#[cfg(test)]
mod tests {
    fn assert_grid_layout(label: &gtk::Label, name: &str) {
        use gtk::pango::ffi::PANGO_ANALYSIS_FLAG_IS_ELLIPSIS;

        let layout = label.layout();
        assert_eq!(label.label(), name, "the layout must keep the complete display text");
        assert_eq!(layout.line_count(), 3, "the name should use all three lines");
        assert!(layout.is_ellipsized());
        let visible = |line: i32| {
            layout.line_readonly(line).unwrap().runs().into_iter()
                .map(|run| run.item())
                .filter(|item| item.analysis().flags() & PANGO_ANALYSIS_FLAG_IS_ELLIPSIS as u8 == 0)
                .map(|item| item.offset()..item.offset() + item.length())
        };
        assert!(visible(0).any(|run| run.start == 0), "the rendered name lost its prefix");
        let suffix = visible(2).find(|run| run.end == name.len() as i32)
            .expect("the rendered name lost its suffix");
        if let Some(extension) = name.rfind('.') {
            assert!(suffix.start <= extension as i32, "the rendered name lost its extension");
        }
    }

    #[test]
    #[ignore = "requires an isolated graphical session"]
    fn grid_name_labels_use_three_lines_and_preserve_suffix() {
        use super::*;
        gtk::init().unwrap();
        let model = gio::ListStore::new::<gio::FileInfo>();
        let items = [
            (format!("{}final.ext", "very long file name ".repeat(8)), gio::FileType::Regular),
            (format!("{}final-folder", "very long folder name ".repeat(8)), gio::FileType::Directory),
            (format!("{}final.ext", "very\nlong\nfile\nname\n".repeat(8)), gio::FileType::Regular),
            ("a.txt".into(), gio::FileType::Regular),
        ];
        for (name, kind) in &items {
            let info = gio::FileInfo::new();
            info.set_display_name(name);
            info.set_name(name);
            info.set_file_type(*kind);
            info.set_icon(&gio::ThemedIcon::new("text-x-generic"));
            info.set_is_hidden(false);
            model.append(&info);
        }
        let selection = gtk::MultiSelection::new(Some(model));
        let grid = gtk::GridView::builder().model(&selection).build();
        grid.set_factory(Some(&grid_factory(None, &grid, &Rc::new(Cell::new(80)))));
        let window = gtk::Window::builder().default_width(480).default_height(320).child(&grid).build();
        window.present();
        window.allocate(480, 320, -1, None);
        for (position, (name, _)) in items.iter().enumerate() {
            let cell = cell_at_position(grid.upcast_ref(), position as u32).unwrap();
            let label = find_name_stack(&cell).unwrap().child_by_name("view").and_downcast::<gtk::Label>().unwrap();
            assert_eq!(cell.tooltip_text().as_deref(), Some(name.as_str()));
            assert!(label.height() >= label.layout().pixel_size().1, "the allocated label clips its text");
            if name == "a.txt" {
                assert!(!label.layout().is_ellipsized());
                assert_eq!(label.layout().line_count(), 1);
            } else {
                assert_grid_layout(&label, name);
            }
        }
        window.close();
    }

    #[test]
    #[ignore = "requires an isolated graphical session and temporary XDG_CONFIG_HOME"]
    fn grid_name_label_width_stays_bounded_and_preserves_full_name() {
        use super::*;
        use super::super as window;
        assert!(std::env::var_os("XDG_CONFIG_HOME").is_some());
        adw::init().unwrap();
        let application = adw::Application::builder().application_id("dev.filescope.GridNamesTest")
            .flags(gio::ApplicationFlags::NON_UNIQUE).build();
        application.register(gio::Cancellable::NONE).unwrap();
        let root = std::env::temp_dir().join(format!("filescope-grid-names-{}", std::process::id()));
        let name = format!("{}résumé.pdf", "élong".repeat(30));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(&name), "fixture").unwrap();
        glib::MainContext::default().block_on(async {
            window::open_files(&application, &[gio::File::for_path(&root)]);
            let app = window::app_state(&application).unwrap();
            gtk::prelude::WidgetExt::activate_action(&app.window, "win.view-mode", Some(&"grid".to_variant())).unwrap();
            let tab = window::navigation::active_tab(&app);
            for _ in 0..200 {
                if tab.selection.n_items() == 1 && tab.grid_view.is_mapped() { break; }
                glib::timeout_future(std::time::Duration::from_millis(10)).await;
            }
            for (zoom, width) in [(48, 760), (160, 600)] {
                window::zoom(&app, zoom - app.zoom.get());
                for _ in 0..3 {
                    // Private Broadway sessions may defer widget allocation without a client.
                    glib::timeout_future(std::time::Duration::from_millis(20)).await;
                    app.window.queue_allocate();
                    app.window.allocate(width, 600, -1, None);
                }
                tab.grid_view.queue_allocate();
                tab.grid_view.allocate(tab.grid_view.width(), tab.grid_view.height(), -1, None);
                let cell = cell_at_position(tab.grid_view.upcast_ref(), 0).unwrap();
                let label = find_name_stack(&cell).unwrap().child_by_name("view").and_downcast::<gtk::Label>().unwrap();
                assert!((1..400).contains(&label.width()), "unbroken Unicode name grew a grid cell");
                assert_eq!(cell.tooltip_text().as_deref(), Some(name.as_str()));
                assert_grid_layout(&label, &name);
                assert!(label.height() >= label.layout().pixel_size().1, "zoomed label clips its text");
            }
            let info = tab.selection.item(0).and_downcast::<gio::FileInfo>().unwrap();
            assert_eq!(info.name(), PathBuf::from(&name));
            tab.selection.select_item(0, true);
            assert!(start_inline_rename(&app, &tab));
            let cell = cell_at_position(tab.grid_view.upcast_ref(), 0).unwrap();
            let entry = find_name_stack(&cell).unwrap().visible_child().and_downcast::<gtk::Entry>().unwrap();
            assert_eq!(entry.text(), name);
            app.window.close();
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires an isolated graphical session and temporary XDG_CONFIG_HOME"]
    fn ctrl_a_selects_inline_rename_text() {
        use super::super as window;
        use super::*;

        let config = glib::user_config_dir().join("filescope");
        assert!(config.starts_with(std::env::temp_dir()));
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(config.join("settings"), "automatic_updates=false\n").unwrap();
        adw::init().unwrap();
        let application = adw::Application::builder()
            .application_id("dev.filescope.InlineRenameKeysTest")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        application.register(gio::Cancellable::NONE).unwrap();
        let root = glib::mkdtemp(std::env::temp_dir().join("filescope-rename-keys-XXXXXX"))
            .expect("create a unique rename test directory");
        std::fs::create_dir(root.join("drafts")).unwrap();
        std::fs::write(root.join("report.txt"), "").unwrap();

        glib::MainContext::default().block_on(async {
            window::open_files(&application, &[gio::File::for_path(&root)]);
            let app = window::app_state(&application).unwrap();
            let tab = window::navigation::active_tab(&app);
            gtk::prelude::WidgetExt::activate_action(
                &app.window, "win.view-mode", Some(&"grid".to_variant()),
            ).unwrap();
            let widget = tab.grid_view.upcast_ref::<gtk::Widget>();
            for _ in 0..200 {
                app.window.allocate(800, 500, -1, None);
                if (0..2).all(|index| cell_at_position(widget, index).is_some()) {
                    break;
                }
                glib::timeout_future(std::time::Duration::from_millis(10)).await;
            }
            let actions = application.actions_for_accel("<ctrl>a");
            assert_eq!(actions.len(), 1);
            let press_ctrl_a = || {
                gtk::prelude::WidgetExt::activate_action(&app.window, &actions[0], None).unwrap();
            };

            for index in 0..2 {
                tab.selection.select_item(index, true);
                assert!(start_inline_rename(&app, &tab));
                let cell = cell_at_position(widget, index).unwrap();
                let entry = find_name_stack(&cell).unwrap().visible_child()
                    .and_downcast::<gtk::Entry>().unwrap();
                entry.select_region(0, 1);
                press_ctrl_a();
                assert_eq!(entry.selection_bounds(), Some((0, entry.text_length() as i32)));
                assert_eq!(tab.selection.selection().size(), 1);
                tab.grid_view.grab_focus();
            }
            press_ctrl_a();
            assert_eq!(tab.selection.selection().size(), 2);
            app.window.close();
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires an isolated graphical session"]
    fn zoom_refreshes_icon_resolution_and_cancels_small_row_thumbnails() {
        use super::*;
        gtk::init().unwrap();
        let info = gio::FileInfo::new();
        info.set_icon(&gio::ThemedIcon::new("text-x-generic"));
        let image = gtk::Image::builder().pixel_size(48).build();
        unsafe { image.set_data("fs-file-info", info.clone()) };
        set_themed_icon(&image, &info);
        resize_names(image.upcast_ref(), 160);
        assert_eq!(image.pixel_size(), 160);
        assert_eq!(unsafe { *image.data::<i32>("fs-theme-size").unwrap().as_ref() }, 160);
        let token = unsafe { *image.data::<u64>("thumb-token").unwrap().as_ref() };
        resize_names(image.upcast_ref(), 22);
        assert_eq!(unsafe { *image.data::<i32>("fs-theme-size").unwrap().as_ref() }, 22);
        assert_ne!(unsafe { *image.data::<u64>("thumb-token").unwrap().as_ref() }, token);
    }

    #[test]
    fn zoom_font_sets_a_real_size_and_grows_in_both_views() {
        let size = |pixels| super::name_font(pixels).iterator().font().0.size();
        assert!(size(48) > 0, "zoom must set a font size, not a font family");
        assert!(size(160) > size(48));
        assert!(size(super::list_icon(160)) > size(super::list_icon(48)));
    }

    use super::{
        claims_view_key, drop_kind, grid_name_chars, list_icon, rename_selection_region, zoom_work, ZoomWork,
    };
    use crate::ops::Kind;
    use gtk::gdk::DragAction;

    #[test]
    fn zoom_work_is_resize_not_rebuild() {
        assert_eq!(zoom_work(Some("grid"), 80, 96), ZoomWork::Resize(96));
        assert_eq!(zoom_work(Some("list"), 80, 96), ZoomWork::Resize(list_icon(96)));
        assert_eq!(zoom_work(Some("grid"), 80, 80), ZoomWork::None);
        assert_eq!(zoom_work(Some("list"), 80, 80), ZoomWork::None);
        assert_eq!(zoom_work(Some("empty"), 80, 96), ZoomWork::None);
        assert_eq!(zoom_work(Some("computer"), 80, 96), ZoomWork::Tiles);
        assert_eq!(zoom_work(Some("trash"), 80, 96), ZoomWork::None);
    }

    #[test]
    fn grid_name_shrinks_when_the_icon_shrinks() {
        assert_eq!(grid_name_chars(80), (10, 13));
        assert_eq!(grid_name_chars(48), (6, 8));
        assert_eq!(grid_name_chars(160), (20, 26));
    }

    #[test]
    fn list_icon_stays_a_third_of_the_grid() {
        assert_eq!(list_icon(48), 22);
        assert_eq!(list_icon(96), 32);
        assert!((22..=32).contains(&list_icon(80)));
    }

    #[test]
    fn bare_space_previews_and_does_not_toggle_selection() {
        let bare = gtk::gdk::ModifierType::empty();
        assert!(claims_view_key(gtk::gdk::Key::space, bare, false));
        assert!(claims_view_key(gtk::gdk::Key::KP_Space, bare, false));
        // Ctrl/Shift+Space stay with GTK, which uses them to change the selection.
        assert!(!claims_view_key(gtk::gdk::Key::space, gtk::gdk::ModifierType::CONTROL_MASK, false));
        assert!(!claims_view_key(gtk::gdk::Key::space, gtk::gdk::ModifierType::SHIFT_MASK, false));
        // Rename and search must still receive the key.
        assert!(!claims_view_key(gtk::gdk::Key::space, bare, true));
        assert!(!claims_view_key(gtk::gdk::Key::BackSpace, bare, true));
    }
    #[test]
    fn inline_rename_preselects_the_stem_not_the_extension() {
        // Typing immediately replaces "photo" but keeps ".jpg".
        assert_eq!(rename_selection_region("photo.jpg", false), (0, 5));
        assert_eq!(rename_selection_region("archive.tar.gz", false), (0, 11)); // "archive.tar"
    }

    #[test]
    fn inline_rename_selects_everything_when_there_is_no_extension_to_keep() {
        assert_eq!(rename_selection_region("README", false), (0, -1));
        assert_eq!(rename_selection_region(".bashrc", false), (0, -1)); // dotfile, not an ext
        assert_eq!(rename_selection_region("My Folder", true), (0, -1)); // folders: whole name
        assert_eq!(rename_selection_region("src.old", true), (0, -1)); // even a dotted folder
    }

    #[test]
    fn inline_rename_region_counts_characters_not_bytes() {
        // Selection offsets are in characters; a multi-byte stem must not overrun.
        assert_eq!(rename_selection_region("résumé.pdf", false), (0, 6));
    }
    #[test]
    fn drop_kind_honours_modifier_then_filesystem() {
        // A drag next to a real dir on the same filesystem.
        let tmp = std::env::temp_dir().join(format!("filescope-drop-{}", std::process::id()));
        let dest = tmp.join("dest");
        std::fs::create_dir_all(&dest).unwrap();
        let src = tmp.join("f");
        std::fs::write(&src, b"x").unwrap();
        let sources = [src];

        // An explicit single action wins regardless of filesystem.
        assert_eq!(drop_kind(DragAction::MOVE, &sources, &dest), Kind::Move);
        assert_eq!(drop_kind(DragAction::COPY, &sources, &dest), Kind::Copy);
        // No modifier (both offered) + same filesystem → move, like Nautilus.
        assert_eq!(drop_kind(DragAction::COPY | DragAction::MOVE, &sources, &dest), Kind::Move);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
