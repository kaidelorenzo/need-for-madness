use super::{Advertisement, MAX_SERVICE_INFO, Peer, service_name};
use std::{
    io,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
};
use windows::{
    Devices::{
        Enumeration::DeviceInformation,
        WiFiDirect::Services::{
            WiFiDirectService, WiFiDirectServiceAdvertisementStatus, WiFiDirectServiceAdvertiser,
            WiFiDirectServiceAutoAcceptSessionConnectedEventArgs, WiFiDirectServiceSession,
            WiFiDirectServiceSessionStatus, WiFiDirectServiceStatus,
        },
    },
    Foundation::TypedEventHandler,
    Storage::Streams::{DataReader, DataWriter, IBuffer},
    core::{HSTRING, IInspectable},
};
fn buffer(bytes: &[u8]) -> windows::core::Result<IBuffer> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(bytes)?;
    writer.DetachBuffer()
}
fn bytes(buffer: &IBuffer) -> windows::core::Result<Vec<u8>> {
    if buffer.Length()? as usize > MAX_SERVICE_INFO {
        return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
            0x8007_0057_u32.cast_signed(),
        )));
    }
    let reader = DataReader::FromBuffer(buffer)?;
    let mut bytes = vec![0; buffer.Length()? as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}
/// Owns the physical group independently of who owns the game-room controls.
pub struct Host {
    protocol: u8,
    advertiser: WiFiDirectServiceAdvertiser,
    accepted: Arc<Mutex<Vec<WiFiDirectServiceSession>>>,
    connected: i64,
    changed: i64,
    errors: async_channel::Receiver<String>,
}
impl Host {
    /// # Errors
    /// Reports absent hardware, denied Wi-Fi Direct capability or native setup failure.
    pub fn start(
        advertisement: &Advertisement,
        activate: impl Fn(SocketAddr) -> io::Result<()> + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let metadata = advertisement.service_info()?;
        let advertiser = WiFiDirectServiceAdvertiser::CreateWiFiDirectServiceAdvertiser(
            &HSTRING::from(service_name(advertisement.protocol)),
        )
        .map_err(io::Error::other)?;
        advertiser
            .SetServiceInfo(&buffer(metadata.as_bytes()).map_err(io::Error::other)?)
            .map_err(io::Error::other)?;
        advertiser
            .SetServiceStatus(WiFiDirectServiceStatus::Available)
            .map_err(io::Error::other)?;
        advertiser
            .SetPreferGroupOwnerMode(true)
            .map_err(io::Error::other)?;
        advertiser
            .SetAutoAcceptSession(true)
            .map_err(io::Error::other)?;
        let accepted = Arc::new(Mutex::new(Vec::<WiFiDirectServiceSession>::new()));
        let (errors, incoming) = async_channel::bounded(1);
        let sessions = accepted.clone();
        let setup_errors = errors.clone();
        let connected = advertiser
            .AutoAcceptSessionConnected(&TypedEventHandler::<
                WiFiDirectServiceAdvertiser,
                WiFiDirectServiceAutoAcceptSessionConnectedEventArgs,
            >::new(move |_, args| {
                if let Some(args) = args.as_ref() {
                    let session = args.Session()?;
                    let mut sessions = sessions.lock().map_err(|_| {
                        windows::core::Error::from_hresult(windows::core::HRESULT(
                            0x8000_4005_u32.cast_signed(),
                        ))
                    })?;
                    sessions.retain(|s| {
                        s.Status()
                            .is_ok_and(|s| s == WiFiDirectServiceSessionStatus::Open)
                    });
                    if sessions.len() < 32 {
                        match endpoints(&session, 0).and_then(|(local, _)| activate(local)) {
                            Ok(()) => sessions.push(session),
                            Err(error) => {
                                let _ = setup_errors.force_send(error.to_string());
                                session.Close()?;
                            }
                        }
                    } else {
                        session.Close()?;
                    }
                }
                Ok(())
            }))
            .map_err(io::Error::other)?;
        let changed =
            match advertiser.AdvertisementStatusChanged(&TypedEventHandler::<
                WiFiDirectServiceAdvertiser,
                IInspectable,
            >::new(move |sender, _| {
                if let Some(sender) = sender.as_ref()
                    && sender.AdvertisementStatus()?
                        == WiFiDirectServiceAdvertisementStatus::Aborted
                {
                    let _ = errors.force_send(format!(
                        "Wi-Fi Direct advertisement failed: {:?}",
                        sender.ServiceError()?
                    ));
                }
                Ok(())
            })) {
                Ok(token) => token,
                Err(e) => {
                    let _ = advertiser.RemoveAutoAcceptSessionConnected(connected);
                    return Err(io::Error::other(e));
                }
            };
        let host = Self {
            protocol: advertisement.protocol,
            advertiser,
            accepted,
            connected,
            changed,
            errors: incoming,
        };
        host.advertiser.Start().map_err(io::Error::other)?;
        Ok(host)
    }
    /// # Errors
    /// Reports failure to update the public listing.
    pub fn update(&self, advertisement: &Advertisement) -> io::Result<()> {
        if advertisement.protocol != self.protocol {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Wi-Fi Direct service protocol cannot change while advertised",
            ));
        }
        self.advertiser
            .SetServiceInfo(
                &buffer(advertisement.service_info()?.as_bytes()).map_err(io::Error::other)?,
            )
            .map_err(io::Error::other)?;
        if self
            .advertiser
            .AdvertisementStatus()
            .map_err(io::Error::other)?
            != WiFiDirectServiceAdvertisementStatus::Started
        {
            self.advertiser.Start().map_err(io::Error::other)?;
        }
        Ok(())
    }
    #[must_use]
    pub fn error(&self) -> Option<String> {
        self.errors.try_recv().ok()
    }
    /// Withdraw discovery without closing already established group sessions.
    /// # Errors
    /// Reports a native stop-advertising failure.
    pub fn hide(&self) -> io::Result<()> {
        self.advertiser.Stop().map_err(io::Error::other)
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        let _ = self
            .advertiser
            .RemoveAdvertisementStatusChanged(self.changed);
        let _ = self
            .advertiser
            .RemoveAutoAcceptSessionConnected(self.connected);
        let _ = self.advertiser.Stop();
        for session in self.accepted.lock().unwrap().drain(..) {
            let _ = session.Close();
        }
    }
}
/// # Errors
/// Reports denied discovery, unavailable radios or native discovery failures.
pub async fn discover(protocol: u8) -> io::Result<Vec<Peer>> {
    let selector = WiFiDirectService::GetSelector(&HSTRING::from(service_name(protocol)))
        .map_err(io::Error::other)?;
    let devices = DeviceInformation::FindAllAsyncAqsFilter(&selector)
        .map_err(io::Error::other)?
        .await
        .map_err(io::Error::other)?;
    // WinRT's collection iterator is apartment-bound. Own the Send device
    // handles before awaiting per-service operations on the I/O executor.
    let devices: Vec<_> = devices.into_iter().take(64).collect();
    let mut peers = Vec::new();
    for device in devices {
        let id = device.Id().map_err(io::Error::other)?;
        let Ok(operation) = WiFiDirectService::FromIdAsync(&id) else {
            continue;
        };
        let Ok(native) = operation.await else {
            continue;
        };
        let Ok(info) = native.RemoteServiceInfo().and_then(|buffer| bytes(&buffer)) else {
            continue;
        };
        if let Ok(advertisement) = Advertisement::from_service_info(&info, protocol) {
            peers.push(Peer {
                device: id.to_string(),
                advertisement,
            });
        }
    }
    Ok(peers)
}
pub struct Lease {
    session: WiFiDirectServiceSession,
    pub local: SocketAddr,
    pub addresses: Vec<SocketAddr>,
}
impl Drop for Lease {
    fn drop(&mut self) {
        let _ = self.session.Close();
    }
}
/// # Errors
/// Reports canceled pairing, link establishment or endpoint inspection failure.
pub async fn connect(peer: &Peer) -> io::Result<Lease> {
    struct Cancel(windows_future::IAsyncOperation<WiFiDirectServiceSession>);
    impl Drop for Cancel {
        fn drop(&mut self) {
            let _ = self.0.Cancel();
        }
    }
    let service = WiFiDirectService::FromIdAsync(&HSTRING::from(peer.device.as_str()))
        .map_err(io::Error::other)?
        .await
        .map_err(io::Error::other)?;
    service
        .SetPreferGroupOwnerMode(false)
        .map_err(io::Error::other)?;
    let operation = service.ConnectAsync().map_err(io::Error::other)?;
    let pending = Cancel(operation.clone());
    let session = operation.await.map_err(io::Error::other)?;
    drop(pending);
    let (local, addresses) = endpoints(&session, peer.advertisement.port).inspect_err(|_| {
        let _ = session.Close();
    })?;
    Ok(Lease {
        session,
        local,
        addresses,
    })
}

// Both ends use the OS-negotiated group adapter. Keep address pairs together
// so a failed connection can never fall back to an unrelated local interface.
fn endpoints(
    session: &WiFiDirectServiceSession,
    port: u16,
) -> io::Result<(SocketAddr, Vec<SocketAddr>)> {
    let mut pairs = Vec::new();
    for pair in session
        .GetConnectionEndpointPairs()
        .map_err(io::Error::other)?
    {
        let local = pair
            .LocalHostName()
            .and_then(|n| n.CanonicalName())
            .map_err(io::Error::other)?;
        let remote = pair
            .RemoteHostName()
            .and_then(|n| n.CanonicalName())
            .map_err(io::Error::other)?;
        let parse = |text: String, port| {
            format!("[{text}]:{port}")
                .parse::<SocketAddr>()
                .or_else(|_| text.parse::<IpAddr>().map(|ip| SocketAddr::new(ip, port)))
        };
        if let (Ok(local), Ok(endpoint)) =
            (parse(local.to_string(), 0), parse(remote.to_string(), port))
            && endpoint.is_ipv4() == local.is_ipv4()
            && !local.ip().is_unspecified()
            && !local.ip().is_multicast()
            && !endpoint.ip().is_unspecified()
            && !endpoint.ip().is_multicast()
        {
            pairs.push((local, endpoint));
        }
    }
    pairs.sort_unstable_by_key(|(local, remote)| (local.is_ipv6(), *local, *remote));
    pairs.dedup();
    let local = pairs
        .first()
        .ok_or_else(|| io::Error::other("Wi-Fi Direct supplied no usable IP endpoint"))?
        .0;
    let addresses = pairs
        .into_iter()
        .filter_map(|(source, remote)| (source == local).then_some(remote))
        .take(16)
        .collect();
    Ok((local, addresses))
}
