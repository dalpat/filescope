use super::*;
use std::time::Duration;

fn text_preview(pane: &Pane, name: &str, text: &str) -> gtk::TextView {
    let file = gio::File::for_path(format!("/tmp/{name}"));
    let info = gio::FileInfo::new();
    info.set_display_name(name);
    pane.show(&file, &info, Some(Loaded::Text(text.to_owned())));
    pane.body.child().and_downcast::<gtk::TextView>().unwrap()
}

fn rendered_style(buffer: &gtk::TextBuffer) -> String {
    buffer
        .property::<glib::Object>("style-scheme")
        .property("id")
}

#[test]
#[ignore = "requires an isolated graphical session with GtkSourceView 5"]
fn preview_code_uses_highlighting_for_supported_language() {
    adw::init().unwrap();
    let manager = adw::StyleManager::default();
    manager.set_color_scheme(adw::ColorScheme::ForceLight);
    let original = "fn main() {\n    let greeting = \"hello\";\n}\n";
    let pane = Pane::new(true);
    // Isolated GTK sessions exercise the tokenizer and its actual GtkTextTag output.
    pane.split
        .set_start_child(Some(&gtk::Box::new(gtk::Orientation::Vertical, 0)));
    let window = gtk::Window::builder()
        .default_width(600)
        .default_height(400)
        .child(&pane.split)
        .build();
    window.present();
    assert!(pane.widget.is_mapped());
    let view = text_preview(&pane, "main.rs", original);
    window.allocate(600, 400, -1, None);
    let buffer = view.buffer();
    assert_eq!(buffer.type_().name(), "GtkSourceBuffer");
    assert_eq!(
        buffer
            .property::<glib::Object>("language")
            .property::<String>("id"),
        "rust"
    );
    glib::MainContext::default().block_on(async {
        for _ in 0..20 {
            if buffer
                .start_iter()
                .tags()
                .iter()
                .any(|tag| tag.property::<bool>("foreground-set"))
            {
                break;
            }
            glib::timeout_future(Duration::from_millis(50)).await;
        }
    });
    assert!(
        buffer
            .start_iter()
            .tags()
            .iter()
            .any(|tag| tag.property::<bool>("foreground-set"))
    );
    let light = rendered_style(&buffer);
    manager.set_color_scheme(adw::ColorScheme::ForceDark);
    assert_ne!(
        rendered_style(&buffer),
        light,
        "the existing buffer follows dark mode"
    );
    manager.set_color_scheme(adw::ColorScheme::ForceLight);
    assert_eq!(rendered_style(&buffer), light);
    assert_eq!(
        buffer.text(&buffer.start_iter(), &buffer.end_iter(), true),
        original
    );
    assert!(!view.is_editable());

    window.close();
}

#[test]
#[ignore = "requires an isolated graphical session"]
fn preview_code_unknown_language_keeps_plain_text() {
    adw::init().unwrap();
    let original = "unknown format with original text\nfinal line\n";
    let pane = Pane::new(true);
    let view = text_preview(&pane, "sample.filescope-unknown-language", original);
    let buffer = view.buffer();
    assert_eq!(buffer.type_(), gtk::TextBuffer::static_type());
    assert!(!view.is_editable());
    assert_eq!(
        buffer.text(&buffer.start_iter(), &buffer.end_iter(), true),
        original
    );
    buffer.select_range(&buffer.start_iter(), &buffer.iter_at_offset(7));
    let (start, end) = buffer
        .selection_bounds()
        .expect("preview text is selectable");
    assert_eq!(buffer.text(&start, &end, true), "unknown");
    assert_eq!(view.wrap_mode(), gtk::WrapMode::None);
    pane.wrap.set_active(true);
    assert_eq!(view.wrap_mode(), gtk::WrapMode::WordChar);
    pane.wrap.set_active(false);
    assert_eq!(view.wrap_mode(), gtk::WrapMode::None);
}
