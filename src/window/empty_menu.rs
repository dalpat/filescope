use super::{
    App, LocationAccess, Place, Tab, commands, folder_context_menu, location_access, navigation,
    view,
};
use adw::prelude::*;
use gtk::{gio, glib};
use std::rc::{Rc, Weak};

pub(super) const ACTION_GROUP: &str = "empty-folder";

struct Target {
    app: Weak<App>,
    tab: Weak<Tab>,
    file: gio::File,
    generation: u64,
}

impl Target {
    fn current(&self) -> Option<Rc<App>> {
        let (app, tab) = (self.app.upgrade()?, self.tab.upgrade()?);
        (app.window.is_visible()
            && Rc::ptr_eq(&navigation::active_tab(&app), &tab)
            && tab.navigation_generation.get() == self.generation
            && location_access(&tab) != LocationAccess::Unavailable
            && !navigation::batch_busy(&tab)
            && matches!(navigation::here(&tab), Some(Place::Folder(file)) if file.equal(&self.file)))
        .then_some(app)
    }

    async fn info(&self, attributes: &str) -> Option<gio::FileInfo> {
        self.file
            .query_info_future(
                attributes,
                gio::FileQueryInfoFlags::NONE,
                glib::Priority::DEFAULT,
            )
            .await
            .ok()
            .filter(|info| info.file_type() == gio::FileType::Directory)
    }
}

fn identity(info: &gio::FileInfo) -> Option<(u32, u64)> {
    (info.has_attribute("unix::device") && info.has_attribute("unix::inode")).then(|| {
        (
            info.attribute_uint32("unix::device"),
            info.attribute_uint64("unix::inode"),
        )
    })
}

fn writable(info: &gio::FileInfo) -> bool {
    info.boolean("access::can-write") && info.boolean("access::can-execute")
}

pub(super) fn show(app: &Rc<App>, tab: &Rc<Tab>, view: &gtk::Widget, x: f64, y: f64) {
    if tab.current_source().is_loading() || location_access(tab) == LocationAccess::Unavailable {
        return;
    }
    let Some(Place::Folder(file)) = navigation::here(tab) else {
        return;
    };
    let target = Rc::new(Target {
        app: Rc::downgrade(app),
        tab: Rc::downgrade(tab),
        file,
        generation: tab.navigation_generation.get(),
    });
    let view = view.downgrade();
    glib::spawn_future_local(async move {
        let Some(info) = target
            .info("standard::type,unix::device,unix::inode,access::*")
            .await
        else {
            return;
        };
        let Some(identity) = identity(&info) else {
            return;
        };
        let (Some(app), Some(view)) = (
            target.current(),
            view.upgrade().filter(WidgetExt::is_mapped),
        ) else {
            return;
        };
        let actions = gio::SimpleActionGroup::new();
        for name in [
            "folder-properties",
            "new-folder",
            "paste",
            "copy-folder-path",
            "open-terminal",
            "bookmark",
            "undo",
            "redo",
        ] {
            let action = gio::SimpleAction::new(name, None);
            if let Some(original) = app.window.lookup_action(name) {
                original
                    .bind_property("enabled", &action, "enabled")
                    .sync_create()
                    .build();
            }
            let target = target.clone();
            action.connect_activate(move |_, _| {
                let target = target.clone();
                glib::spawn_future_local(async move {
                    activate(&target, name, identity).await;
                });
            });
            actions.add_action(&action);
        }
        view.insert_action_group(ACTION_GROUP, Some(&actions));
        view::popup_context_menu(
            &view,
            &folder_context_menu(&app, true, writable(&info)),
            x,
            y,
        );
    });
}

async fn activate(target: &Target, name: &str, expected: (u32, u64)) {
    let attributes = if name == "folder-properties" {
        "standard::*,time::*,unix::*,owner::*"
    } else {
        "standard::type,unix::device,unix::inode,access::*"
    };
    let Some(info) = target.info(attributes).await else {
        return;
    };
    let Some(app) = target.current() else {
        return;
    };
    if identity(&info) != Some(expected) {
        return;
    }
    if name == "folder-properties" {
        commands::properties_dialog(&app, &target.file, &info);
    } else if (!matches!(name, "new-folder" | "paste") || writable(&info))
        && let Some(action) = app.window.lookup_action(name).filter(ActionExt::is_enabled)
    {
        action.activate(None);
    }
}
