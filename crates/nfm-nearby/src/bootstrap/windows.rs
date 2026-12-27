use super::super::Credentials;
use futures::channel::oneshot;
use std::io;
use windows::{
    Devices::WiFi::{WiFiAccessStatus, WiFiAdapter, WiFiConnectionStatus, WiFiReconnectionKind},
    Networking::Connectivity::NetworkAuthenticationType,
    Security::Credentials::PasswordCredential,
    core::{GUID, HSTRING},
};

pub(super) struct Link {
    adapter: WiFiAdapter,
    id: GUID,
    ssid: HSTRING,
    owned: bool,
}

impl Link {
    pub fn matches(&self, interface: &if_addrs::Interface) -> bool {
        GUID::try_from(interface.adapter_name.trim_matches(['{', '}'])) == Ok(self.id)
    }
    fn current(&self) -> windows::core::Result<HSTRING> {
        self.adapter
            .NetworkAdapter()?
            .GetConnectedProfileAsync()?
            .join()?
            .WlanConnectionProfileDetails()?
            .GetConnectedSsid()
    }
    pub fn disconnect(self) {
        if self.owned && self.current().is_ok_and(|ssid| ssid == self.ssid) {
            let _ = self.adapter.Disconnect();
        }
    }
}

pub(super) fn connect(credentials: &Credentials, cancel: &oneshot::Sender<()>) -> io::Result<Link> {
    let access = WiFiAdapter::RequestAccessAsync()?.join()?;
    if access != WiFiAccessStatus::Allowed {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Allow Wi-Fi and location access in Windows Settings to join a hotspot",
        ));
    }
    let ssid = HSTRING::from(&credentials.ssid);
    let adapters = WiFiAdapter::FindAllAdaptersAsync()?.join()?;
    for adapter in adapters {
        adapter.ScanAsync()?.join()?;
        let report = adapter.NetworkReport()?;
        for network in report.AvailableNetworks()? {
            if network.Ssid()? != ssid
                || network.SecuritySettings()?.NetworkAuthenticationType()?
                    != NetworkAuthenticationType::RsnaPsk
            {
                continue;
            }
            let id = adapter.NetworkAdapter()?.NetworkAdapterId()?;
            let mut link = Link {
                adapter,
                id,
                ssid,
                owned: false,
            };
            if link.current().is_ok_and(|name| name == link.ssid) {
                return Ok(link);
            }
            if cancel.is_canceled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let password = PasswordCredential::new()?;
            password.SetPassword(&HSTRING::from(&credentials.password))?;
            let status = link
                .adapter
                .ConnectWithPasswordCredentialAsync(
                    &network,
                    WiFiReconnectionKind::Manual,
                    &password,
                )?
                .join()?
                .ConnectionStatus()?;
            if status != WiFiConnectionStatus::Success {
                return Err(io::Error::other(format!(
                    "Windows could not join the hotspot ({status:?})"
                )));
            }
            link.owned = true;
            return Ok(link);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "Cannot find the WPA2 hotspot. Check Wi-Fi and location access.",
    ))
}
