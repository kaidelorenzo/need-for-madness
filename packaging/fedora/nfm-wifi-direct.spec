# Binary packaging of the locked workspace build. See README.md.
Name: nfm-wifi-direct
Version: 0.1.0
Release: 2%{?dist}
Summary: Optional Wi-Fi Direct helper for Need for Madness
License: MPL-2.0
Source0: nfm-wifi-direct
Source1: nfm-wifi-direct.service
Source2: org.needformadness.WifiDirect1.service
Source3: org.needformadness.WifiDirect1.conf
Source4: org.needformadness.wifi-direct.policy
Source5: LICENSE
Requires: NetworkManager-wifi
Requires: wpa_supplicant
Requires: iw
Requires: polkit
Requires: systemd
%global debug_package %{nil}

%description
D-Bus activated helper that temporarily manages a Wi-Fi Direct group for
a local game after polkit authorization.

%install
install -Dm755 %{SOURCE0} %{buildroot}%{_libexecdir}/%{name}
install -Dm644 %{SOURCE1} %{buildroot}%{_prefix}/lib/systemd/system/%{name}.service
install -Dm644 %{SOURCE2} %{buildroot}%{_datadir}/dbus-1/system-services/org.needformadness.WifiDirect1.service
install -Dm644 %{SOURCE3} %{buildroot}%{_datadir}/dbus-1/system.d/org.needformadness.WifiDirect1.conf
install -Dm644 %{SOURCE4} %{buildroot}%{_datadir}/polkit-1/actions/org.needformadness.wifi-direct.policy
install -Dm644 %{SOURCE5} %{buildroot}%{_datadir}/licenses/%{name}/LICENSE

%files
%license %{_datadir}/licenses/%{name}/LICENSE
%{_libexecdir}/%{name}
%{_prefix}/lib/systemd/system/%{name}.service
%{_datadir}/dbus-1/system-services/org.needformadness.WifiDirect1.service
%{_datadir}/dbus-1/system.d/org.needformadness.WifiDirect1.conf
%{_datadir}/polkit-1/actions/org.needformadness.wifi-direct.policy

%changelog
* Sun Dec 27 2026 Need for Madness contributors - 0.1.0-2
- Share the managed Wi-Fi station and require a separate P2P interface.

* Sun Dec 27 2026 Need for Madness contributors - 0.1.0-1
- Package the optional Wi-Fi Direct helper and desktop authorization policy.
