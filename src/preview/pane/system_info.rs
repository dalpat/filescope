use std::path::Path;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::format::human_size;

pub(super) fn read(wayland_socket: Option<&Path>) -> [(&'static str, String); 8] {
    let os = glib::os_info("PRETTY_NAME").or_else(|| glib::os_info("NAME"));
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").ok();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .or_else(|_| std::env::var("XDG_SESSION_DESKTOP"))
        .ok();
    let session = if wayland_socket.is_some() {
        Some("Wayland".to_owned())
    } else {
        std::env::var("XDG_SESSION_TYPE").ok()
    };
    [
        ("Operating system", value(os.as_deref())),
        ("Kernel", value(kernel.as_deref())),
        ("Architecture", std::env::consts::ARCH.to_owned()),
        ("Memory", value(memory().as_deref())),
        ("Root filesystem (/)", value(storage().as_deref())),
        ("Desktop", value(desktop.as_deref())),
        ("Session", value(session.as_deref())),
        (
            "Window manager / compositor",
            value(wayland_socket.and_then(compositor)),
        ),
    ]
}

fn value(text: Option<&str>) -> String {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("Unavailable")
        .to_owned()
}

fn memory() -> Option<String> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kib = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?;
    Some(format!("{} total", human_size(kib.checked_mul(1024)?)))
}

fn storage() -> Option<String> {
    let info = gio::File::for_path("/")
        .query_filesystem_info("filesystem::free,filesystem::size", gio::Cancellable::NONE)
        .ok()?;
    let size = info.attribute_uint64("filesystem::size");
    (size > 0 && info.has_attribute("filesystem::free")).then(|| {
        format!(
            "{} free of {}",
            human_size(info.attribute_uint64("filesystem::free")),
            human_size(size)
        )
    })
}

fn compositor(path: &Path) -> Option<&'static str> {
    // Identify the local Wayland socket owner rather than guessing from the desktop name.
    let socket = gio::Socket::new(
        gio::SocketFamily::Unix,
        gio::SocketType::Stream,
        gio::SocketProtocol::Default,
    )
    .ok()?;
    socket.set_blocking(false);
    gio::prelude::SocketExt::connect(
        &socket,
        &gio::UnixSocketAddress::new(path),
        gio::Cancellable::NONE,
    )
    .ok()?;
    let pid = socket.credentials().ok()?.unix_pid().ok()?;
    let executable = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    Some(match executable.file_name()?.to_str()? {
        "gnome-shell" => "GNOME Shell (Mutter)",
        "kwin_wayland" => "KWin",
        "mutter" => "Mutter",
        "sway" => "Sway",
        "Hyprland" => "Hyprland",
        "weston" => "Weston",
        "niri" => "niri",
        "cosmic-comp" => "COSMIC",
        "labwc" => "labwc",
        "wayfire" => "Wayfire",
        _ => return None,
    })
}
