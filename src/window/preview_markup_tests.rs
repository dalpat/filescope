use super::*;

fn select(tab: &Rc<Tab>, name: &str) {
    navigation::select_names(tab, &[name.to_owned()], || {});
}

async fn show(tab: &Rc<Tab>, name: &str) {
    for _ in 0..10 {
        select(tab, name);
        settle().await;
        if has_preview_label(tab, name) {
            return;
        }
    }
    panic!("{name} never reached the preview pane");
}

fn buffer_text(buffer: &gtk::TextBuffer) -> glib::GString {
    buffer.text(&buffer.start_iter(), &buffer.end_iter(), true)
}

fn has_tag(buffer: &gtk::TextBuffer, text: &str, name: &str) -> bool {
    let Some((position, _)) =
        buffer
            .start_iter()
            .forward_search(text, gtk::TextSearchFlags::TEXT_ONLY, None)
    else {
        return false;
    };
    position
        .tags()
        .iter()
        .any(|tag| tag.name().as_deref() == Some(name))
}

#[test]
#[ignore = "requires an isolated graphical session and temporary XDG_CONFIG_HOME"]
fn preview_markdown_and_html_show_document_structure() {
    let (_application, app, tab, root) = fixture();
    std::fs::write(
        root.join("notes.md"),
        "# File notes\n\nA paragraph.\n\n- First item\n\n```rust\nlet x = 2;\n```\n",
    )
    .unwrap();
    std::fs::write(root.join("notes.html"), "<!doctype html><html><head><title>Page title</title></head><body><h1>File notes</h1><p>A paragraph.</p><ul><li>First item</ul><pre><code>let x = 2;</code></pre></body></html>").unwrap();
    glib::MainContext::default().block_on(async {
        for name in ["notes.md", "notes.html"] {
            show(&tab, name).await;
            let view = text_view(&tab);
            assert!(!view.is_editable());
            let buffer = view.buffer();
            let text = buffer_text(&buffer);
            assert!(
                text.starts_with("File notes"),
                "{name} did not render the heading: {text}"
            );
            assert!(text.contains("A paragraph."));
            assert!(text.contains("• First item"));
            assert!(has_tag(&buffer, "File notes", "markup-heading"));
            assert!(has_tag(&buffer, "let x", "markup-code"));
        }
    });
    cleanup(&app, root);
}

#[test]
#[ignore = "requires an isolated graphical session and temporary XDG_CONFIG_HOME"]
fn preview_markdown_formats_tasks_inline_code_and_tables() {
    let (_application, app, tab, root) = fixture();
    std::fs::write(
        root.join("course.md"),
        "**Part one** uses `tool_use`.\n\n- [x] Done\n- [ ] Next\n\n| Word | Meaning |\n| --- | :---: |\n| LLM | A **language model** |\n| Code | `<tag>a\\|b` |\n\nAfter the table.\n",
    )
    .unwrap();
    glib::MainContext::default().block_on(async {
        show(&tab, "course.md").await;
        let view = text_view(&tab);
        let buffer = view.buffer();
        assert!(buffer_text(&buffer).contains("Part one uses tool_use."));
        assert!(buffer_text(&buffer).contains("☑ Done\n☐ Next"));
        assert!(has_tag(&buffer, "Part one", "markup-strong"));
        assert!(has_tag(&buffer, "tool_use", "markup-code"));
        let cells: Vec<_> = widgets(tab.preview_pane.widget.upcast_ref())
            .into_iter()
            .filter(|widget| widget.has_css_class("fs-markdown-table-cell"))
            .filter_map(|widget| widget.downcast::<gtk::Label>().ok())
            .collect();
        assert!(cells.iter().all(|cell| cell.is_selectable()));
        assert_eq!(
            cells.iter().map(|cell| cell.text()).collect::<Vec<_>>(),
            ["Word", "Meaning", "LLM", "A language model", "Code", "<tag>a|b"],
        );
        assert!(widgets(tab.preview_pane.widget.upcast_ref()).into_iter()
            .filter_map(|widget| widget.downcast::<gtk::TextView>().ok())
            .any(|view| buffer_text(&view.buffer()).as_str() == "After the table."));
    });
    cleanup(&app, root);
}

#[test]
#[ignore = "requires an isolated graphical session and temporary XDG_CONFIG_HOME"]
fn preview_markup_is_passive_and_has_safe_fallback() {
    let (_application, app, tab, root) = fixture();
    std::fs::write(
        root.join("secret.txt"),
        "resource contents must stay private",
    )
    .unwrap();
    std::fs::write(root.join("safe.html"), format!(
        "<h1>Local &amp; passive</h1><style>hidden style</style><SCRIPT>hidden script</SCRIPT><img src='file://{}' alt='> markup' onload='should not run'><iframe src='https://example.invalid'>hidden frame</iframe><a href='https://example.invalid'>plain link text</a>",
        root.join("secret.txt").display(),
    )).unwrap();
    let malformed = "<p title='unterminated>Broken markup";
    std::fs::write(root.join("broken.html"), malformed).unwrap();
    glib::MainContext::default().block_on(async {
        show(&tab, "safe.html").await;
        let text = buffer_text(&text_view(&tab).buffer());
        assert!(text.starts_with("Local & passive"), "{text}");
        assert!(text.contains("plain link text"));
        for hidden in [
            "<img",
            "hidden style",
            "hidden script",
            "hidden frame",
            "should not run",
            "resource contents",
        ] {
            assert!(!text.contains(hidden), "exposed {hidden}");
        }
        show(&tab, "broken.html").await;
        assert_eq!(buffer_text(&text_view(&tab).buffer()), malformed);

        select(&tab, "safe.html");
        tab.preview_pane.set_visible(false);
        select(&tab, "wide.png");
        tab.preview_pane.set_visible(true);
        for _ in 0..10 {
            if has_preview_label(&tab, "wide.png") {
                break;
            }
            settle().await;
        }
        assert!(has_preview_label(&tab, "wide.png"));
        assert!(picture(&tab).paintable().is_some());
        assert!(!has_preview_label(&tab, "safe.html"));
    });
    cleanup(&app, root);
}
