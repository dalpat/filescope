use super::{
    App, BackgroundWork, STATE_KEY, app_state, preview, recovery, save_settings,
    terminal::CloseActivity,
};
use adw::prelude::*;
use gtk::{gio, glib};
use std::cell::Cell;
use std::rc::Rc;

pub(super) fn connect(app: &Rc<App>) {
    let state = Rc::new(Cell::new(false));
    let window_state = state.clone();
    let window_app = app.clone();
    app.window.connect_close_request(move |_| {
        if window_state.get() {
            return glib::Propagation::Stop;
        }
        let terminals: Vec<_> = window_app
            .tabs
            .borrow()
            .iter()
            .filter_map(|tab| tab.terminal.close_activity())
            .collect();
        if !terminals.is_empty() || BackgroundWork::operations_active() {
            request(&window_app, &window_state, None, terminals);
            return glib::Propagation::Stop;
        }
        finish_window(&window_app);
        glib::Propagation::Proceed
    });

    let tab_app = app.clone();
    app.tab_view.connect_close_page(move |view, page| {
        if view.n_pages() <= 1 || state.get() {
            view.close_page_finish(page, false);
            return glib::Propagation::Stop;
        }
        let terminal = tab_app
            .tabs
            .borrow()
            .iter()
            .find(|tab| tab.page.borrow().as_ref() == Some(page))
            .and_then(|tab| tab.terminal.close_activity());
        if let Some(terminal) = terminal {
            request(&tab_app, &state, Some(page.clone()), vec![terminal]);
        } else {
            finish_tab(&tab_app, page);
        }
        glib::Propagation::Stop
    });
}

fn request(
    app: &Rc<App>,
    state: &Rc<Cell<bool>>,
    page: Option<adw::TabPage>,
    terminals: Vec<CloseActivity>,
) {
    state.set(true);
    let state = state.clone();
    let weak = Rc::downgrade(app);
    glib::spawn_future_local(async move {
        let terminal_busy = !terminals.is_empty()
            && gio::spawn_blocking(move || terminals.into_iter().any(CloseActivity::has_work))
                .await
                .unwrap_or(true);
        let Some(app) = weak
            .upgrade()
            .filter(|app| app.window.application().is_some())
        else {
            return;
        };
        let background = page.is_none() && BackgroundWork::operations_active();
        if !terminal_busy && !background {
            finish_request(&app, &state, page.as_ref(), true);
            return;
        }
        let heading = if page.is_some() {
            "Close tab?"
        } else {
            "Close Filescope?"
        };
        let terminal = "Terminal commands may be interrupted when the shell closes.";
        let operations =
            "File operations continue in the background. Transfers that need a decision will stop.";
        let body = match (terminal_busy, background) {
            (true, true) => format!("{terminal}\n\n{operations}"),
            (true, false) => terminal.to_owned(),
            _ => operations.to_owned(),
        };
        let dialog = adw::AlertDialog::new(Some(heading), Some(&body));
        dialog.add_responses(&[("cancel", "Cancel"), ("close", "Close")]);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        // Adwaita forwards another window-close request to the visible dialog.
        dialog.set_can_close(false);
        if terminal_busy {
            dialog.set_response_appearance("close", adw::ResponseAppearance::Destructive);
        }
        let active_dialog = dialog.downgrade();
        dialog.choose(&app.window, gio::Cancellable::NONE, move |response| {
            if let Some(dialog) = active_dialog.upgrade() {
                dialog.force_close();
            }
            if let Some(app) = weak
                .upgrade()
                .filter(|app| app.window.application().is_some())
            {
                finish_request(&app, &state, page.as_ref(), response == "close");
            }
        });
    });
}

fn finish_request(app: &Rc<App>, state: &Cell<bool>, page: Option<&adw::TabPage>, accepted: bool) {
    state.set(false);
    match page {
        Some(page) if accepted && app.tab_view.n_pages() > 1 => finish_tab(app, page),
        Some(page) => app.tab_view.close_page_finish(page, false),
        None if accepted => {
            finish_window(app);
            app.window.destroy();
        }
        None => {}
    }
}

fn finish_tab(app: &App, page: &adw::TabPage) {
    for tab in app
        .tabs
        .borrow()
        .iter()
        .filter(|tab| tab.page.borrow().as_ref() == Some(page))
    {
        recovery::remember(app, tab);
        tab.shutdown();
    }
    app.tabs
        .borrow_mut()
        .retain(|tab| tab.page.borrow().as_ref() != Some(page));
    app.tab_view.close_page_finish(page, true);
}

fn finish_window(app: &Rc<App>) {
    app.location.stop();
    preview::close_sushi(&app.window);
    save_settings(app);
    for tab in app.tabs.borrow().iter() {
        tab.shutdown();
    }
    // The search service can outlive the window and must reopen fresh state.
    if let Some(application) = app.window.application().and_downcast::<adw::Application>()
        && app_state(&application)
            .as_ref()
            .is_some_and(|current| Rc::ptr_eq(current, app))
    {
        unsafe { application.steal_data::<Rc<App>>(STATE_KEY) };
    }
}
