Name:           filescope
Version:        %{filescope_version}
Release:        %{?filescope_release}%{!?filescope_release:1}%{?dist}
Summary:        Native local file manager with previews and tabs
License:        GPL-3.0-or-later
URL:            https://github.com/dalpat/filescope
Source0:        filescope-%{version}.tar.gz
ExclusiveArch:  x86_64
BuildRequires:  gcc, gcc-c++, make, pkgconf-pkg-config, gtk4-devel >= 4.16, libadwaita-devel >= 1.5, vte291-gtk4-devel >= 0.70, python3
Requires:       gtk4 >= 4.16, libadwaita >= 1.5, vte291-gtk4 >= 0.70
Requires:       python3, xdg-utils, curl, tar, unzip, zip, xz
Recommends:     gdk-pixbuf2-tools

%description
Filescope provides grid, list and column views, previews and an embedded terminal.
This distribution is updated by DNF; it does not replace its own executable.

%prep
%setup -q

%build
FILESCOPE_DISTRIBUTION=rpm cargo build --release --locked --offline

%install
python3 packaging/stage.py --binary "${CARGO_TARGET_DIR:-target}/release/filescope" --dest %{buildroot} --channel rpm

%files
%license /usr/share/doc/filescope/LICENSE
/usr/bin/filescope
/usr/bin/filescope-migration-check
/usr/share/applications/dev.filescope.Filescope.desktop
/usr/share/icons/hicolor/scalable/apps/dev.filescope.Filescope.svg
/usr/share/metainfo/dev.filescope.Filescope.metainfo.xml
/usr/share/dbus-1/services/dev.filescope.Filescope.service
/usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.filescope.service
/usr/share/gnome-shell/search-providers/dev.filescope.Filescope.search-provider.ini
/usr/share/xdg-desktop-portal/portals/zz-filescope.portal
/usr/share/filescope/distribution.json
/usr/share/doc/filescope/THIRD_PARTY_LICENSES
