use super::*;
use crate::window::{self, ViewMode, navigation};
use std::time::Duration;

const SHORTCUTS: [(gdk::Key, gdk::ModifierType); 2] = [
    (gdk::Key::i, gdk::ModifierType::CONTROL_MASK),
    (gdk::Key::Return, gdk::ModifierType::ALT_MASK),
];

fn fixture() -> (adw::Application, Rc<window::App>, PathBuf) {
    let config = glib::user_config_dir().join("filescope");
    assert!(config.starts_with(std::env::temp_dir()));
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("settings"), "automatic_updates=false\n").unwrap();
    let root = std::env::temp_dir().join("properties-shortcut");
    std::fs::create_dir_all(root.join("folder")).unwrap();
    std::fs::write(root.join("file.txt"), "file").unwrap();
    std::fs::write(root.join("folder/child.txt"), "child").unwrap();
    adw::init().unwrap();
    gtk::Settings::default()
        .unwrap()
        .set_gtk_enable_animations(false);
    let application = adw::Application::builder()
        .application_id("dev.filescope.PropertiesShortcutTest")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    application.register(gio::Cancellable::NONE).unwrap();
    window::open_files(&application, &[gio::File::for_path(&root)]);
    let app = window::app_state(&application).unwrap();
    (application, app, root)
}

async fn until(condition: impl Fn() -> bool) {
    for _ in 0..200 {
        if condition() {
            return;
        }
        glib::timeout_future(Duration::from_millis(10)).await;
    }
    panic!("widget state did not settle");
}

fn select(model: &gtk::MultiSelection, name: &str) -> u32 {
    let position = (0..model.n_items())
        .find(|&position| {
            model
                .item(position)
                .and_downcast::<gio::FileInfo>()
                .is_some_and(|info| info.name() == Path::new(name))
        })
        .unwrap_or_else(|| panic!("missing {name}"));
    model.select_item(position, true);
    position
}

fn focus_is_in(app: &window::App, view: &gtk::Widget) -> bool {
    gtk::prelude::RootExt::focus(&app.window)
        .is_some_and(|widget| widget == *view || widget.is_ancestor(view))
}

fn captured_key(view: &gtk::Widget, key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
    let controllers = view.observe_controllers();
    (0..controllers.n_items())
        .filter_map(|index| {
            controllers
                .item(index)
                .and_downcast::<gtk::EventControllerKey>()
        })
        .filter(|controller| controller.propagation_phase() == gtk::PropagationPhase::Capture)
        .any(|controller| {
            controller.emit_by_name::<bool>("key-pressed", &[&key, &0u32, &modifiers])
        })
}

fn has_label(widget: &gtk::Widget, text: &str) -> bool {
    if widget
        .downcast_ref::<gtk::Label>()
        .is_some_and(|label| label.text() == text)
    {
        return true;
    }
    let mut child = widget.first_child();
    while let Some(widget) = child {
        if has_label(&widget, text) {
            return true;
        }
        child = widget.next_sibling();
    }
    false
}

async fn assert_properties(app: &window::App, view: &gtk::Widget, name: &str) {
    for (key, modifiers) in SHORTCUTS {
        view.grab_focus();
        assert!(focus_is_in(app, view));
        let action = app.window.lookup_action("properties").unwrap();
        until(|| action.is_enabled()).await;
        assert!(
            captured_key(view, key, modifiers),
            "{key:?} with {modifiers:?} did not activate for {name}"
        );
        until(|| app.window.visible_dialog().is_some()).await;
        let dialog = app.window.visible_dialog().unwrap();
        assert_eq!(dialog.title(), "Properties");
        assert!(
            has_label(&dialog.child().unwrap(), name),
            "Properties opened the wrong item"
        );
        dialog.close();
        until(|| app.window.visible_dialog().is_none()).await;
    }
}

#[test]
#[ignore = "requires isolated GTK and temporary XDG directories"]
fn properties_shortcuts_open_the_focused_file_or_folder() {
    let (_application, app, root) = fixture();
    let tab = navigation::active_tab(&app);
    glib::MainContext::default().block_on(async {
        window::set_view_mode(&app, ViewMode::Grid);
        until(|| tab.grid_view.is_mapped() && tab.selection.n_items() == 2).await;
        select(&tab.selection, "file.txt");
        assert_properties(&app, tab.grid_view.upcast_ref(), "file.txt").await;

        window::set_view_mode(&app, ViewMode::List);
        until(|| tab.column_view.is_mapped() && tab.selection.n_items() == 2).await;
        select(&tab.selection, "folder");
        assert_properties(&app, tab.column_view.upcast_ref(), "folder").await;
        assert!(!captured_key(
            tab.column_view.upcast_ref(),
            gdk::Key::Return,
            gdk::ModifierType::empty()
        ));

        window::set_view_mode(&app, ViewMode::Columns);
        until(|| {
            tab.columns
                .selection()
                .is_some_and(|selection| selection.n_items() == 2)
        })
        .await;
        let parent = tab.columns.view().unwrap();
        parent.grab_focus();
        let selection = tab.columns.selection().unwrap();
        let folder = select(&selection, "folder");
        parent.emit_by_name::<()>("activate", &[&folder]);
        until(|| {
            tab.columns
                .selection()
                .is_some_and(|selection| selection.n_items() == 1)
        })
        .await;
        let child = tab.columns.view().unwrap();
        select(&tab.columns.selection().unwrap(), "child.txt");
        assert_properties(&app, child.upcast_ref(), "child.txt").await;
        assert_properties(&app, parent.upcast_ref(), "folder").await;
    });
    app.window.close();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires isolated GTK, a terminal shell, and temporary XDG directories"]
fn properties_shortcuts_respect_selection_and_editing_focus() {
    let (application, app, root) = fixture();
    let tab = navigation::active_tab(&app);
    glib::MainContext::default().block_on(async {
        window::set_view_mode(&app, ViewMode::List);
        until(|| tab.column_view.is_mapped() && tab.selection.n_items() == 2).await;
        until(|| window::location_access(&tab) == window::LocationAccess::Local).await;
        let view = tab.column_view.upcast_ref::<gtk::Widget>();
        assert!(tab.column_view.grab_focus());
        for (selected, active) in [(0, false), (2, false), (1, true)] {
            match selected {
                0 => {
                    tab.selection.unselect_all();
                }
                2 => {
                    tab.selection.select_all();
                }
                _ => {
                    select(&tab.selection, "file.txt");
                }
            }
            assert_eq!(
                app.window.lookup_action("properties").unwrap().is_enabled(),
                active
            );
            if !active {
                for (key, modifiers) in SHORTCUTS {
                    assert!(!captured_key(view, key, modifiers));
                }
                assert!(app.window.visible_dialog().is_none());
            }
        }
        assert!(start_inline_rename(&app, &tab));
        assert!(focus_is_text_input(view));
        for (key, modifiers) in SHORTCUTS {
            assert!(!captured_key(view, key, modifiers));
        }
        assert!(app.window.visible_dialog().is_none());

        tab.terminal.toggle(Some(&root));
        until(|| {
            gtk::prelude::RootExt::focus(&app.window)
                .is_some_and(|widget| widget.is::<vte::Terminal>())
        })
        .await;
        assert!(!focus_is_in(&app, view));
        assert!(application.accels_for_action("win.properties").is_empty());
        tab.terminal.shutdown();
    });
    app.window.close();
    std::fs::remove_dir_all(root).unwrap();
}
