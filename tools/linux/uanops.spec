# The program is built already, so nothing here may change it or look for its debug information.
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
%global _binary_payload w19.zstdio
# The same input makes the same package, and it does not name the computer it was made on.
%global use_source_date_epoch_as_buildtime 1
%global clamp_mtime_to_source_date_epoch 1
%global _buildhost uanops

Name: uanops
Version: %{version}
Release: 1
Summary: Keep your local Node.js projects running and patched
License: AGPL-3.0-only
URL: https://github.com/Uan-OpenSource/uanops
Vendor: Uan Software
BuildArch: x86_64
# By the names of the libraries, which are the same on Fedora and openSUSE. What the program is linked to is added by rpm.
Requires: libxcb.so.1()(64bit)
Requires: libxkbcommon.so.0()(64bit)
Requires: libxkbcommon-x11.so.0()(64bit)
Requires: libwayland-client.so.0()(64bit)
Requires: curl
Requires: git
Recommends: libvulkan.so.1()(64bit)
Recommends: libfontconfig.so.1()(64bit)
Recommends: xdg-desktop-portal
Recommends: xdg-utils

%description
UanOps starts and stops your dev servers, finds outdated and vulnerable
packages, and installs updates in the project's own folder. It runs the
project's checks before and after, and can put everything back.

Node.js is needed too. Install it the way your projects expect.

%install
cp -a %{tree}/. %{buildroot}/

%files
/usr/bin/uanops
/usr/share/applications/uanops.desktop
/usr/share/icons/hicolor/scalable/apps/uanops.svg
/usr/share/icons/hicolor/256x256/apps/uanops.png
%dir /usr/share/doc/uanops
%doc /usr/share/doc/uanops/INSTALL.txt
%doc /usr/share/doc/uanops/README.txt
%dir /usr/share/licenses/uanops
%license /usr/share/licenses/uanops/LICENSE.txt
%license /usr/share/licenses/uanops/THIRD-PARTY-NOTICES.txt
