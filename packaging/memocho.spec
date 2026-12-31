# Packs what scripts/package-rpm.sh has already built.
%global app_id io.github.TheKeiki.Memocho
# The program comes without symbols.
%global debug_package %{nil}

Name:           memocho
Version:        %{app_version}
Release:        1%{?dist}
Summary:        A small notepad
Summary(es):    Un bloc de notas pequeño
License:        MIT
URL:            https://github.com/TheKeiki/Memocho

BuildRequires:  desktop-file-utils
Requires:       hicolor-icon-theme
# Loaded while running, so rpm cannot see them.
Requires:       vulkan-loader%{?_isa}
Requires:       libwayland-client%{?_isa}
Recommends:     mesa-vulkan-drivers%{?_isa}
Recommends:     xdg-desktop-portal

%description
Memocho opens fast, stays out of the way and does not lose what you write.

%description -l es
Memocho abre rápido, no estorba y no pierde lo que escribes.

%install
install -Dm755 %{root}/target/dist/memocho %{buildroot}%{_bindir}/memocho
install -Dm644 %{root}/packaging/%{app_id}.desktop -t %{buildroot}%{_datadir}/applications
install -Dm644 %{root}/packaging/%{app_id}.metainfo.xml -t %{buildroot}%{_metainfodir}
install -Dm644 %{root}/assets/icon/memocho.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/%{app_id}.svg
for size in 16 24 32; do
    install -Dm644 %{root}/assets/icon/memocho-$size.svg %{buildroot}%{_datadir}/icons/hicolor/${size}x$size/apps/%{app_id}.svg
done
install -Dm644 %{root}/LICENSE %{root}/NOTICE %{licenses} -t %{buildroot}%{_licensedir}/%{name}

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/%{app_id}.desktop

%files
%license %{_licensedir}/%{name}
%{_bindir}/memocho
%{_datadir}/applications/%{app_id}.desktop
%{_metainfodir}/%{app_id}.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/%{app_id}.svg
