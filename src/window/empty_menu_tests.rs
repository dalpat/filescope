use super::*;
use gtk::gdk;
use std::time::{Duration, Instant};

fn fixture() -> (adw::Application, Rc<App>, Rc<Tab>, PathBuf) {
    let config = glib::user_config_dir().join("filescope");
    assert!(config.starts_with(std::env::temp_dir()));
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("settings"), "automatic_updates=false\n").unwrap();
    let root = std::env::temp_dir().join(format!("empty-menu-{}", std::process::id()));
    std::fs::create_dir_all(root.join("first-empty")).unwrap();
    std::fs::create_dir(root.join("second-empty")).unwrap();
    std::fs::write(root.join("clipboard.txt"), "copied").unwrap();
    adw::init().unwrap();
    gtk::Settings::default()
        .unwrap()
        .set_gtk_enable_animations(false);
    let application = adw::Application::builder()
        .application_id("dev.filescope.EmptyMenuTest")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    application.register(gio::Cancellable::NONE).unwrap();
    open_files(
        &application,
        &[gio::File::for_path(root.join("first-empty"))],
    );
    let app = app_state(&application).unwrap();
    let tab = navigation::active_tab(&app);
    (application, app, tab, root)
}

async fn until(expected: &str, ready: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready() {
        assert!(Instant::now() < deadline, "{expected}");
        glib::timeout_future(Duration::from_millis(20)).await;
    }
}

async fn placeholder(tab: &Tab) -> gtk::Widget {
    until("empty folder did not load", || {
        tab.view_stack.visible_child_name().as_deref() == Some("empty")
            && location_access(tab) == LocationAccess::Local
    })
    .await;
    tab.view_stack.visible_child().unwrap()
}

fn context_popup(view: &gtk::Widget) -> Option<gtk::PopoverMenu> {
    // The view owns the popover while it is parented.
    unsafe {
        view.data::<gtk::PopoverMenu>("fs-context-menu")
            .map(|menu| menu.as_ref().clone())
    }
}

async fn right_click(view: &gtk::Widget) -> gtk::PopoverMenu {
    let controllers = view.observe_controllers();
    let gesture = (0..controllers.n_items())
        .filter_map(|i| controllers.item(i).and_downcast::<gtk::GestureClick>())
        .find(|gesture| gesture.button() == gdk::BUTTON_SECONDARY)
        .expect("empty background has no secondary-click controller");
    let previous = context_popup(view);
    gesture.emit_by_name::<()>("pressed", &[&1i32, &18.0_f64, &18.0_f64]);
    until("the secondary click did not present a menu", || {
        context_popup(view).is_some_and(|menu| Some(menu) != previous)
    })
    .await;
    context_popup(view).unwrap()
}

fn menu_action(menu: &gio::MenuModel, label: &str) -> Option<String> {
    (0..menu.n_items()).find_map(|index| {
        let text = menu.item_attribute_value(index, "label", Some(glib::VariantTy::STRING));
        if text.as_ref().and_then(glib::Variant::str) == Some(label) {
            return menu
                .item_attribute_value(index, "action", Some(glib::VariantTy::STRING))
                .and_then(|value| value.str().map(str::to_owned));
        }
        menu.item_link(index, "section")
            .and_then(|section| menu_action(&section, label))
    })
}

fn find_label(widget: &gtk::Widget, text: &str) -> Option<gtk::Widget> {
    if widget
        .downcast_ref::<gtk::Label>()
        .is_some_and(|label| label.text() == text)
    {
        return Some(widget.clone());
    }
    let mut child = widget.first_child();
    while let Some(widget) = child {
        if let Some(found) = find_label(&widget, text) {
            return Some(found);
        }
        child = widget.next_sibling();
    }
    None
}

#[test]
#[ignore = "requires isolated GTK and the temporary XDG fixture"]
fn empty_folder_context_menu_uses_applicable_background_actions() {
    let (_application, app, tab, root) = fixture();
    glib::MainContext::default().block_on(async {
        for mode in [ViewMode::Grid, ViewMode::List, ViewMode::Columns] {
            set_view_mode(&app, mode);
            let view = if mode == ViewMode::Columns {
                until("empty column did not load", || {
                    tab.columns.view().is_some()
                        && !tab.current_source().is_loading()
                        && location_access(&tab) == LocationAccess::Local
                })
                .await;
                tab.columns.view().unwrap().upcast()
            } else {
                placeholder(&tab).await
            };
            let clipboard = app.window.clipboard();
            clipboard.set_text("not a file clipboard");
            let background = if mode == ViewMode::Columns {
                find_label(tab.columns.widget.upcast_ref(), "This Folder Is Empty").unwrap()
            } else {
                view.clone()
            };
            let menu = right_click(&background).await;
            let model = menu.menu_model().unwrap();
            for label in ["New Folder", "Properties", "Copy Path"] {
                assert!(
                    menu_action(&model, label).is_some(),
                    "{mode:?} lacks {label}"
                );
            }
            for label in ["Paste", "Rename…", "Select All"] {
                assert!(
                    menu_action(&model, label).is_none(),
                    "{mode:?} offered {label}"
                );
            }
            menu.popdown();

            let file = gio::File::for_path(root.join("clipboard.txt"));
            let bytes = glib::Bytes::from_owned(format!("{}\r\n", file.uri()).into_bytes());
            clipboard
                .set_content(Some(&gdk::ContentProvider::for_bytes(URI_LIST, &bytes)))
                .unwrap();
            until("the clipboard did not retain the file provider", || {
                clipboard_has_files(&app)
            })
            .await;
            let menu = right_click(&view).await;
            let model = menu.menu_model().unwrap();
            let paste = menu_action(&model, "Paste").unwrap_or_else(|| {
                panic!(
                    "{mode:?} lost Paste; clipboard offers {:?}",
                    clipboard.formats().mime_types()
                );
            });
            let create = menu_action(&model, "New Folder").unwrap();
            if mode == ViewMode::Columns {
                view.activate_action(&paste, None).unwrap();
                until("paste did not target the empty column", || {
                    root.join("first-empty/clipboard.txt").exists()
                })
                .await;
                view.activate_action(&create, None).unwrap();
                until("New Folder did not target the empty column", || {
                    root.join("first-empty/New Folder").is_dir()
                })
                .await;
                assert!(!root.join("New Folder").exists());
            }
            menu.popdown();
        }
        app.window.close();
    });
}

#[test]
#[ignore = "requires isolated GTK and the temporary XDG fixture"]
fn empty_folder_properties_targets_the_visible_directory() {
    let (_application, app, tab, root) = fixture();
    glib::MainContext::default().block_on(async {
        let view = placeholder(&tab).await;
        let menu = right_click(&view).await;
        let properties = menu_action(&menu.menu_model().unwrap(), "Properties").unwrap();
        view.activate_action(&properties, None).unwrap();
        until("folder Properties did not open", || {
            app.window.visible_dialog().is_some()
        })
        .await;
        let dialog = app.window.visible_dialog().unwrap();
        assert!(find_label(dialog.upcast_ref(), "first-empty").is_some());
        assert!(find_label(dialog.upcast_ref(), "second-empty").is_none());
        dialog.close();
        menu.popdown();

        let menu = right_click(&view).await;
        let properties = menu_action(&menu.menu_model().unwrap(), "Properties").unwrap();
        view.activate_action(&properties, None).unwrap();
        navigation::navigate(&app, &tab, gio::File::for_path(root.join("second-empty")));
        placeholder(&tab).await;
        let _ = view.activate_action(&properties, None);
        glib::timeout_future(Duration::from_millis(200)).await;
        assert!(
            app.window.visible_dialog().is_none(),
            "old Properties request followed navigation"
        );

        let view = placeholder(&tab).await;
        let menu = right_click(&view).await;
        let model = menu.menu_model().unwrap();
        let properties = menu_action(&model, "Properties").unwrap();
        let create = menu_action(&model, "New Folder").unwrap();
        std::fs::rename(root.join("second-empty"), root.join("original")).unwrap();
        std::fs::create_dir(root.join("second-empty")).unwrap();
        view.activate_action(&properties, None).unwrap();
        view.activate_action(&create, None).unwrap();
        glib::timeout_future(Duration::from_millis(200)).await;
        assert!(
            app.window.visible_dialog().is_none(),
            "Properties accepted a replacement directory"
        );
        assert!(!root.join("second-empty/New Folder").exists());
        app.window.close();
    });
}
