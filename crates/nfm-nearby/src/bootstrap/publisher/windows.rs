use super::{Address, group_address};
use crate::bootstrap::{Credentials, client::ADAPTER};
use std::{
    io,
    net::SocketAddr,
    time::{Duration, Instant},
};
use windows::{
    Devices::WiFiDirect::{
        WiFiDirectAdvertisementPublisher as Publisher,
        WiFiDirectAdvertisementPublisherStatus as Status,
    },
    Networking::Connectivity::NetworkInformation,
    Security::Credentials::PasswordCredential,
    core::HSTRING,
};

fn wireless_addresses() -> io::Result<Vec<Address>> {
    const IEEE_802_11: u32 = 71;
    let mut addresses = Vec::new();
    for name in NetworkInformation::GetHostNames()? {
        let Ok(ip) = name.CanonicalName()?.to_string_lossy().parse() else {
            continue;
        };
        let Ok(adapter) = name.IPInformation().and_then(|info| info.NetworkAdapter()) else {
            continue;
        };
        if adapter.IanaInterfaceType()? == IEEE_802_11 {
            addresses.push(Address {
                adapter: adapter.NetworkAdapterId()?.to_u128(),
                ip,
            });
        }
    }
    Ok(addresses)
}

struct Group {
    publisher: Publisher,
    _ownership: futures::lock::MutexGuard<'static, ()>,
}

impl Drop for Group {
    fn drop(&mut self) {
        let _ = self.publisher.Stop();
    }
}

pub(in crate::bootstrap) struct Lease {
    group: Group,
    address: Address,
}
impl Lease {
    pub(in crate::bootstrap) async fn monitor(self) -> io::Result<()> {
        loop {
            nfm_runtime::sleep(Duration::from_secs(1)).await;
            if self.group.publisher.Status()? != Status::Started
                || !wireless_addresses()?.contains(&self.address)
            {
                return Err(io::Error::other("Windows stopped the Wi-Fi hotspot"));
            }
        }
    }
}

pub(in crate::bootstrap) async fn start(
    id: u64,
    port: u16,
) -> io::Result<(Lease, Credentials, SocketAddr)> {
    let ownership = ADAPTER.lock().await;
    let credentials = Credentials::generate(id)?;
    let publisher = Publisher::new()?;
    let advertisement = publisher.Advertisement()?;
    advertisement.SetIsAutonomousGroupOwnerEnabled(true)?;
    let legacy = advertisement.LegacySettings()?;
    legacy.SetIsEnabled(true)?;
    legacy.SetSsid(&HSTRING::from(&credentials.ssid))?;
    let password = PasswordCredential::new()?;
    password.SetPassword(&HSTRING::from(&credentials.password))?;
    legacy.SetPassphrase(&password)?;

    let before = wireless_addresses()?;
    publisher.Start()?;
    // Own the publisher before yielding so Back, timeout and setup errors
    // all stop this group without touching a user-managed Mobile Hotspot.
    let group = Group {
        publisher,
        _ownership: ownership,
    };
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match group.publisher.Status()? {
            Status::Created => {}
            Status::Started => {
                if let Some(address) = group_address(&before, &wireless_addresses()?)? {
                    let endpoint = SocketAddr::new(address.ip.into(), port);
                    return Ok((Lease { group, address }, credentials, endpoint));
                }
            }
            _ => {
                return Err(io::Error::other(
                    "Windows could not start the hotspot. Check Wi-Fi Direct support and turn off Mobile Hotspot.",
                ));
            }
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Windows did not assign a Wi-Fi hotspot address",
            ));
        }
        nfm_runtime::sleep(Duration::from_millis(200)).await;
    }
}
