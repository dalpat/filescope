//! Use the optional GtkSourceView runtime without adding a package dependency.

use std::ffi::{CString, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::sync::OnceLock;

use adw::prelude::*;
use gtk::glib::translate::{from_glib_full, from_glib_none};
use gtk::{gio, glib};

type DefaultManager = unsafe extern "C" fn() -> *mut c_void;
type FindLanguage = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> *mut c_void;
type FindScheme = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void;
type NewBuffer = unsafe extern "C" fn(*mut c_void) -> *mut gtk::ffi::GtkTextBuffer;
type NewView = unsafe extern "C" fn(*mut gtk::ffi::GtkTextBuffer) -> *mut gtk::ffi::GtkWidget;
type SetScheme = unsafe extern "C" fn(*mut gtk::ffi::GtkTextBuffer, *mut c_void);

struct SourceView {
    language_manager: DefaultManager,
    find_language: FindLanguage,
    new_buffer: NewBuffer,
    new_view: NewView,
    scheme_manager: DefaultManager,
    find_scheme: FindScheme,
    set_scheme: SetScheme,
}

impl SourceView {
    fn load() -> Option<Self> {
        // Each cast uses the native GtkSourceView 5 signature. GtkSourceBuffer
        // inherits GtkTextBuffer, so both buffer types share the C pointer ABI.
        unsafe {
            let library = libc::dlopen(
                c"libgtksourceview-5.so.0".as_ptr(),
                libc::RTLD_NOW | libc::RTLD_LOCAL,
            );
            if library.is_null() {
                return None;
            }
            macro_rules! symbol {
                ($name:literal) => {{
                    let address = libc::dlsym(library, $name.as_ptr());
                    if address.is_null() {
                        return None;
                    }
                    std::mem::transmute(address)
                }};
            }
            let api = (|| {
                let init: unsafe extern "C" fn() = symbol!(c"gtk_source_init");
                let api = Self {
                    language_manager: symbol!(c"gtk_source_language_manager_get_default"),
                    find_language: symbol!(c"gtk_source_language_manager_guess_language"),
                    new_buffer: symbol!(c"gtk_source_buffer_new_with_language"),
                    new_view: symbol!(c"gtk_source_view_new_with_buffer"),
                    scheme_manager: symbol!(c"gtk_source_style_scheme_manager_get_default"),
                    find_scheme: symbol!(c"gtk_source_style_scheme_manager_get_scheme"),
                    set_scheme: symbol!(c"gtk_source_buffer_set_style_scheme"),
                };
                init();
                Some(api)
            })();
            // Registered GTK types and their callbacks need the successful library for the process lifetime.
            if api.is_none() {
                libc::dlclose(library);
            }
            api
        }
    }

    fn apply_scheme(&self, buffer: &gtk::TextBuffer, dark: bool) {
        let names = if dark {
            [c"Adwaita-dark", c"oblivion"]
        } else {
            [c"Adwaita", c"classic"]
        };
        unsafe {
            let manager = (self.scheme_manager)();
            for name in names {
                let scheme = (self.find_scheme)(manager, name.as_ptr());
                if !scheme.is_null() {
                    (self.set_scheme)(buffer.as_ptr(), scheme);
                    break;
                }
            }
        }
    }
}

pub(super) fn view_for(file: &gio::File) -> Option<gtk::TextView> {
    static RUNTIME: OnceLock<Option<SourceView>> = OnceLock::new();
    let name = CString::new(file.basename()?.as_os_str().as_bytes()).ok()?;
    let source = RUNTIME.get_or_init(SourceView::load).as_ref()?;
    // Called only while building the GTK preview. The language is borrowed
    // from the default manager, and the buffer constructor transfers ownership.
    let buffer: gtk::TextBuffer = unsafe {
        let manager = (source.language_manager)();
        let language = (source.find_language)(manager, name.as_ptr(), std::ptr::null());
        if language.is_null() {
            return None;
        }
        let buffer = (source.new_buffer)(language);
        if buffer.is_null() {
            return None;
        }
        from_glib_full(buffer)
    };
    let manager = adw::StyleManager::default();
    source.apply_scheme(&buffer, manager.is_dark());
    manager.connect_closure(
        "notify::dark",
        false,
        glib::closure_local!(
            #[watch]
            buffer,
            move |manager: adw::StyleManager, _: glib::ParamSpec| {
                source.apply_scheme(&buffer, manager.is_dark());
            }
        ),
    );
    // GtkSourceView requests highlighting for the visible region as it draws.
    unsafe {
        let view = (source.new_view)(buffer.as_ptr());
        if view.is_null() {
            return None;
        }
        let widget: gtk::Widget = from_glib_none(view);
        widget.downcast().ok()
    }
}
