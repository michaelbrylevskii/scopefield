Name:           scopefield
Version:        %{scopefield_version}
Release:        1%{?dist}
Summary:        GNOME camera for USB microscopes
License:        MIT
URL:            https://github.com/michaelbrylevskii/scopefield
Requires:       gstreamer1-plugins-base
Requires:       gstreamer1-plugins-good
Recommends:     gstreamer1-plugin-gtk4

%description
Live preview, full-resolution photos, and video capture with camera profiles
and support for compatible shutter buttons.

%global debug_package %{nil}
%install
cd %{scopefield_source}
bash packaging/install.sh "$PWD/target/release/scopefield" "%{buildroot}%{_prefix}" \
    "%{buildroot}%{_datadir}" "%{buildroot}%{_licensedir}/scopefield"

%files
%license %{_licensedir}/scopefield/LICENSE
%license %{_licensedir}/scopefield/THIRD_PARTY_NOTICES.txt
%{_bindir}/scopefield
%{_datadir}/applications/io.github.michaelbrylevskii.Scopefield.desktop
%{_datadir}/metainfo/io.github.michaelbrylevskii.Scopefield.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/io.github.michaelbrylevskii.Scopefield.png
