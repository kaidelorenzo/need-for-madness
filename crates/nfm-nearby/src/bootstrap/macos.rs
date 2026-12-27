use super::super::Credentials;
use corewlan::{LocationAuthorization, Security, WiFiClient, location_authorization};
use futures::channel::oneshot;
use std::{io, time::Duration};

pub(super) struct Link {
    interface: String,
    ssid: String,
    owned: bool,
}

impl Link {
    pub fn matches(&self, interface: &if_addrs::Interface) -> bool {
        interface.name == self.interface
    }
    pub fn disconnect(self) {
        if self.owned
            && let Ok(client) = WiFiClient::shared()
            && let Some(interface) = client.interface_with_name(Some(&self.interface))
            && interface
                .ssid()
                .is_ok_and(|name| name.as_ref() == Some(&self.ssid))
        {
            interface.disassociate();
        }
    }
}

// CoreWLAN can redact network names without authorization. Keep the
// manager on the main run loop and never request location updates.
pub(super) async fn authorize() -> io::Result<()> {
    if location_authorization() == LocationAuthorization::NotDetermined {
        dispatch2::DispatchQueue::main().exec_async(|| {
            thread_local! {
                static MANAGER: Option<corelocation::LocationManager> = corelocation::LocationManager::new().ok();
            }
            MANAGER.with(|manager| {
                if let Some(manager) = manager {
                    manager.request_when_in_use_authorization();
                }
            });
        });
        while location_authorization() == LocationAuthorization::NotDetermined {
            nfm_runtime::sleep(Duration::from_millis(150)).await;
        }
    }
    if !location_authorization().is_authorized() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Allow Location Services for Need for Madness to find the Wi-Fi hotspot",
        ));
    }
    Ok(())
}

pub(super) fn connect(credentials: &Credentials, cancel: &oneshot::Sender<()>) -> io::Result<Link> {
    let client = WiFiClient::shared().map_err(io::Error::other)?;
    let interface = client
        .interface()
        .filter(corewlan::Interface::power_on)
        .ok_or_else(|| io::Error::other("Enable Wi-Fi to join the hotspot"))?;
    let mut link = Link {
        interface: interface
            .interface_name()
            .ok_or_else(|| io::Error::other("Missing Wi-Fi interface name"))?,
        ssid: credentials.ssid.clone(),
        owned: false,
    };
    let network = interface
        .scan_for_networks_with_name(Some(&link.ssid))
        .map_err(io::Error::other)?
        .into_iter()
        .find(|network| {
            network.ssid().as_ref() == Some(&link.ssid)
                && network.supports_security(Security::Wpa2Personal)
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Cannot find the WPA2 hotspot"))?;
    if interface.ssid().map_err(io::Error::other)?.as_ref() != Some(&link.ssid) {
        if cancel.is_canceled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        interface
            .associate_to_network(&network, Some(&credentials.password))
            .map_err(|_| io::Error::other("macOS could not join the hotspot"))?;
        link.owned = true;
    }
    Ok(link)
}
