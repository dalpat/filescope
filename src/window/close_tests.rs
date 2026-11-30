use super::*;
use std::path::Path;
use std::time::{Duration, Instant};
use vte::prelude::TerminalExt;

async fn until(condition: impl Fn() -> bool, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(Instant::now() < deadline, "{expected}");
        glib::timeout_future(Duration::from_millis(20)).await;
    }
}

fn fixture() -> (adw::Application, PathBuf) {
    let config = glib::user_config_dir().join("filescope");
    assert!(config.starts_with(std::env::temp_dir()));
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("settings"), "automatic_updates=false\n").unwrap();
    let root = std::env::temp_dir().join("close-tests");
    std::fs::create_dir_all(root.join("dest")).unwrap();
    adw::init().unwrap();
    gtk::Settings::default()
        .unwrap()
        .set_gtk_enable_animations(false);
    let app = adw::Application::builder()
        .application_id("dev.filescope.CloseTest")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    (app, root)
}

fn open(application: &adw::Application, root: &Path, tabs: usize) -> Rc<App> {
    open_files(application, &vec![gio::File::for_path(root); tabs]);
    app_state(application).unwrap()
}

fn action(app: &App, name: &str) {
    app.window.lookup_action(name).expect(name).activate(None);
}

async fn confirmation(app: &App) -> adw::AlertDialog {
    until(
        || app.window.visible_dialog().is_some() || !app.window.is_visible(),
        "expected a close confirmation",
    )
    .await;
    app.window
        .visible_dialog()
        .and_downcast()
        .expect("active work should keep the window open for confirmation")
}

fn find_widget<T: IsA<gtk::Widget>>(
    widget: &gtk::Widget,
    matches: &impl Fn(&T) -> bool,
) -> Option<T> {
    if let Some(found) = widget.downcast_ref::<T>().filter(|found| matches(found)) {
        return Some(found.clone());
    }
    let mut child = widget.first_child();
    while let Some(w) = child {
        if let Some(found) = find_widget(&w, matches) {
            return Some(found);
        }
        child = w.next_sibling();
    }
    None
}

async fn start_terminal(tab: &Tab, root: &Path, command: &[u8], marker: &str) {
    tab.terminal.toggle(Some(root));
    let term = find_widget(tab.terminal.widget().upcast_ref(), &|_: &vte::Terminal| {
        true
    })
    .unwrap();
    until(|| term.pty().is_some(), "terminal didn't start").await;
    term.feed_child(command);
    until(
        || root.join(marker).exists(),
        "terminal command didn't start",
    )
    .await;
}

fn respond(dialog: &adw::AlertDialog, label: &str) {
    let button = find_widget(dialog.upcast_ref(), &|button: &gtk::Button| {
        button.label().as_deref() == Some(label)
    })
    .expect(label);
    button.emit_clicked();
}

pub(super) async fn accept_window_close(app: &App) {
    app.window.close();
    until(
        || !app.window.is_visible() || window_confirmation(app).is_some(),
        "window did not close or offer confirmation",
    )
    .await;
    if let Some(dialog) = window_confirmation(app) {
        respond(&dialog, "Close");
        until(
            || !app.window.is_visible(),
            "confirmed window did not close",
        )
        .await;
    }
}

pub(super) fn window_confirmation(app: &App) -> Option<adw::AlertDialog> {
    app.window
        .visible_dialog()
        .and_downcast::<adw::AlertDialog>()
        .filter(|dialog| dialog.heading().as_deref() == Some("Close Filescope?"))
}

#[test]
#[ignore = "requires isolated GTK and temporary XDG directories"]
fn close_shortcuts_handle_final_idle_tab() {
    let (application, root) = fixture();
    glib::MainContext::default().block_on(async {
        let app = open(&application, &root, 2);
        action(&app, "close-tab");
        assert!(app.window.is_visible());
        assert_eq!(app.tab_view.n_pages(), 1);
        action(&app, "close-tab");
        until(
            || !app.window.is_visible(),
            "Ctrl+W did not close the final tab",
        )
        .await;
        assert!(app_state(&application).is_none());

        let app = open(&application, &root, 2);
        let quit = application.accels_for_action("win.close-window");
        assert_eq!(
            quit.first().and_then(|accel| gtk::accelerator_parse(accel)),
            gtk::accelerator_parse("<ctrl>q"),
        );
        action(&app, "close-window");
        until(
            || !app.window.is_visible(),
            "Ctrl+Q did not close the window",
        )
        .await;
    });
}

#[test]
#[ignore = "requires isolated GTK, a real terminal shell, and temporary XDG directories"]
fn close_confirmation_preserves_terminal_and_file_work_on_cancel() {
    let (application, root) = fixture();
    let app = open(&application, &root, 1);
    glib::MainContext::default().block_on(async {
        let tab = navigation::active_tab(&app);
        start_terminal(
            &tab,
            &root,
            b"/bin/sh -c 'touch shell-ready; for i in 1 2 3 4 5 6 7 8 9 10; do if test -e shell-release; then touch shell-finished; break; fi; sleep 0.5; done'\n",
            "shell-ready",
        )
        .await;
        assert!(application.accels_for_action("win.close-tab").is_empty());
        assert!(application.accels_for_action("win.close-window").is_empty());
        std::fs::write(root.join("source"), b"copied bytes").unwrap();
        let (release, paused) = crate::ops::pause_next_copy();
        commands::start_job(
            &app,
            crate::ops::Kind::Copy,
            vec![root.join("source")],
            root.join("dest"),
            true,
        );
        paused.recv_timeout(Duration::from_secs(3)).unwrap();
        app.window.close();
        let dialog = confirmation(&app).await;
        let body = dialog.body();
        assert!(body.contains("Terminal"), "{body}");
        assert!(body.contains("background"), "{body}");
        app.window.close();
        assert_eq!(confirmation(&app).await, dialog);
        respond(&dialog, "Cancel");
        until(|| app.window.visible_dialog().is_none(), "cancel didn't close the prompt").await;
        assert!(app.window.is_visible() && tab.terminal.has_live_session());
        assert_eq!(app.tab_view.n_pages(), 1);

        release.send(()).unwrap();
        std::fs::write(root.join("shell-release"), []).unwrap();
        until(
            || root.join("shell-finished").exists() && !BackgroundWork::active(),
            "cancel interrupted the terminal command or copy",
        )
        .await;
        assert_eq!(std::fs::read(root.join("dest/source")).unwrap(), b"copied bytes");
    });
}

#[test]
#[ignore = "requires isolated GTK and temporary XDG directories"]
fn confirmed_close_uses_existing_work_lifecycle() {
    let (application, root) = fixture();
    let app = open(&application, &root, 1);
    glib::MainContext::default().block_on(async {
        commands::run_tool(
            &app,
            "Extracting example",
            vec![
                "/usr/bin/timeout".into(),
                "5".into(),
                "/bin/sh".into(),
                "-c".into(),
                "until test -e extract-release; do sleep 0.02; done; printf extracted > result"
                    .into(),
            ],
            &root,
            |_, _| {},
        );
        app.window.close();
        let dialog = confirmation(&app).await;
        assert!(dialog.body().contains("background"));
        respond(&dialog, "Close");
        until(
            || app_state(&application).is_none(),
            "confirmed close didn't shut down the window",
        )
        .await;
        assert!(
            BackgroundWork::active(),
            "closing released the archive's application hold"
        );
        std::fs::write(root.join("extract-release"), []).unwrap();
        until(
            || !BackgroundWork::active(),
            "archive work didn't finish after close",
        )
        .await;
        assert_eq!(std::fs::read(root.join("result")).unwrap(), b"extracted");
    });
}

#[test]
#[ignore = "requires isolated GTK, a real terminal shell, and temporary XDG directories"]
fn closing_an_idle_tab_with_a_background_shell_job_requires_confirmation() {
    let (application, root) = fixture();
    let app = open(&application, &root, 2);
    glib::MainContext::default().block_on(async {
        let tab = navigation::active_tab(&app);
        start_terminal(
            &tab,
            &root,
            b"/bin/sh -c 'touch job-ready; for i in 1 2 3 4 5 6 7 8 9 10; do if test -e job-release; then touch job-finished; break; fi; sleep 0.5; done' &\n",
            "job-ready",
        )
        .await;
        action(&app, "close-tab");
        let dialog = confirmation(&app).await;
        assert_eq!(dialog.heading().as_deref(), Some("Close tab?"));
        assert_eq!(app.tab_view.n_pages(), 2);
        respond(&dialog, "Cancel");
        until(
            || app.window.visible_dialog().is_none(),
            "cancel didn't close the prompt",
        )
        .await;
        std::fs::write(root.join("job-release"), []).unwrap();
        until(|| root.join("job-finished").exists(), "background job didn't finish").await;
        // Allow the interactive shell to reap the completed child before asking again.
        glib::timeout_future(Duration::from_millis(100)).await;
        action(&app, "close-tab");
        until(|| app.tab_view.n_pages() == 1, "idle shell blocked closing a tab").await;
        assert!(app.window.is_visible());
    });
}
