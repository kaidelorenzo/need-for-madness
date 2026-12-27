use super::{Command, Driver, Event, MAX_DISCOVERED, MAX_MESSAGE, MAX_PEERS, QUEUE};
use futures::{FutureExt, select};
use multipeerconnectivity::{
    CertificatePolicy, EncryptionPreference, NearbyServiceAdvertiser, NearbyServiceBrowser,
    NearbyServiceBrowserDelegate, PeerId, Session, SessionDelegate, SessionSendDataMode,
    SessionState,
    async_api::{AdvertiserEvent, AdvertiserEventStream},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};
const SERVICE: &str = "nfm-casual";
const CONTEXT: &[u8] = b"NFM-casual-1";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Owner {
    local: PeerId,
    session: Session,
    browser: NearbyServiceBrowser,
    advertiser: Option<(NearbyServiceAdvertiser, AdvertiserEventStream)>,
    peers: BTreeMap<u64, PeerId>,
    visible: BTreeSet<u64>,
}
impl Owner {
    fn new(id: u64, events: &async_channel::Sender<Callback>) -> Result<Self> {
        let local = PeerId::new(format!("NFM-{id:016x}"))?;
        let mut session = Session::new(
            &local,
            EncryptionPreference::Required,
            CertificatePolicy::AcceptAll,
        )?;
        let state_events = events.clone();
        session.set_callbacks(
            SessionDelegate::new()
                .on_state(move |peer, state| emit(&state_events, Callback::State(peer, state)))
                .on_data({
                    let events = events.clone();
                    move |peer, bytes| {
                        if bytes.len() > MAX_MESSAGE {
                            emit(&events, Callback::Overflow);
                        } else {
                            emit(&events, Callback::Data(peer, bytes));
                        }
                    }
                }),
        );
        let mut browser = NearbyServiceBrowser::new(&local, SERVICE)?;
        browser.set_callbacks(
            NearbyServiceBrowserDelegate::new()
                .on_found({
                    let events = events.clone();
                    move |peer, props| {
                        emit(
                            &events,
                            Callback::Found(peer, props.unwrap_or_default().into_iter().collect()),
                        );
                    }
                })
                .on_lost({
                    let events = events.clone();
                    move |peer| emit(&events, Callback::Lost(peer))
                })
                .on_error({
                    let events = events.clone();
                    move |error| emit(&events, Callback::Error(error.to_string()))
                }),
        );
        Ok(Self {
            local,
            session,
            browser,
            advertiser: None,
            peers: BTreeMap::new(),
            visible: BTreeSet::new(),
        })
    }
    fn command(&mut self, command: Command) -> Result<()> {
        match command {
            Command::PairOnJoin { .. } => {}
            Command::Browse(true) => self.browser.start_browsing_for_peers(),
            Command::Browse(false) => self.browser.stop_browsing_for_peers(),
            Command::Advertise(properties) => {
                if let Some((previous, _)) = self.advertiser.take() {
                    previous.stop_advertising_peer();
                }
                if let Some(properties) = properties {
                    validate_properties(&properties)?;
                    let properties = properties.into_iter().collect();
                    let advertiser =
                        NearbyServiceAdvertiser::new(&self.local, Some(&properties), SERVICE)?;
                    let events = AdvertiserEventStream::subscribe(&advertiser, 32);
                    advertiser.start_advertising_peer();
                    self.advertiser = Some((advertiser, events));
                }
            }
            Command::Invite(id) => {
                let peer = self
                    .peers
                    .get(&id)
                    .ok_or_else(|| io::Error::other("Nearby peer is no longer available"))?;
                self.browser
                    .invite_peer(peer, &self.session, Some(CONTEXT), 10.0);
            }
            Command::Send {
                peer,
                bytes,
                reliable,
            } => {
                if bytes.len() > MAX_MESSAGE {
                    return Err(io::Error::other("Nearby message exceeds its limit").into());
                }
                let peer = self
                    .peers
                    .get(&peer)
                    .ok_or_else(|| io::Error::other("Nearby peer disconnected"))?;
                let mode = if reliable {
                    SessionSendDataMode::Reliable
                } else {
                    SessionSendDataMode::Unreliable
                };
                self.session.send(&bytes, &[peer], mode)?;
            }
            Command::Disconnect => self.session.disconnect(),
        }
        Ok(())
    }
    fn invitation(&self, event: AdvertiserEvent) -> Result<()> {
        match event {
            AdvertiserEvent::ReceivedInvitation {
                peer,
                context,
                handle,
            } => {
                if peer_id(&peer).is_some()
                    && context.as_deref() == Some(CONTEXT)
                    && self.session.connected_peers().len() + 1 < MAX_PEERS
                {
                    handle.accept(&self.session);
                } else {
                    handle.decline();
                }
            }
            AdvertiserEvent::AdvertisingFailed(error) => {
                return Err(io::Error::other(error.to_string()).into());
            }
            _ => {}
        }
        Ok(())
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        self.browser.stop_browsing_for_peers();
        if let Some((advertiser, _)) = &self.advertiser {
            advertiser.stop_advertising_peer();
        }
        self.session.disconnect();
    }
}
enum Input {
    Command(Command),
    Callback(Callback),
    Advertisement(AdvertiserEvent),
    Closed,
}
pub(super) async fn run(driver: &Driver) -> Result<()> {
    let (events, incoming) = async_channel::bounded(QUEUE);
    let mut owner = Owner::new(driver.id, &events)?;
    loop {
        // Drop borrowed receive futures before mutating native ownership.
        let input = {
            let advertisement = async {
                match &owner.advertiser {
                    Some((_, events)) => events.next().await,
                    None => futures::future::pending().await,
                }
            }
            .fuse();
            futures::pin_mut!(advertisement);
            select! {
                command = driver.commands.recv().fuse() => command.map_or(Input::Closed, Input::Command),
                event = incoming.recv().fuse() => event.map_or(Input::Closed, Input::Callback),
                event = advertisement => event.map_or(Input::Closed, Input::Advertisement),
            }
        };
        match input {
            Input::Closed => return Ok(()),
            Input::Command(command) => {
                let peer = match &command {
                    Command::Send { peer, .. } | Command::Invite(peer) => Some(*peer),
                    _ => None,
                };
                if let Err(error) = owner.command(command) {
                    if let Some(peer) = peer {
                        if !driver.publish(Event::Disconnected(peer)) {
                            return Ok(());
                        }
                    } else {
                        return Err(error);
                    }
                }
            }
            Input::Advertisement(event) => owner.invitation(event)?,
            Input::Callback(event) => {
                match &event {
                    Callback::Found(peer, _) => {
                        if let Some(id) = peer_id(peer)
                            && owner.visible.len() < MAX_DISCOVERED
                        {
                            owner.visible.insert(id);
                        }
                    }
                    Callback::Lost(peer) => {
                        if let Some(id) = peer_id(peer) {
                            owner.visible.remove(&id);
                        }
                    }
                    _ => {}
                }
                let prune = matches!(
                    event,
                    Callback::Lost(_) | Callback::State(_, SessionState::NotConnected)
                );
                if let Some(event) = translate(event, &mut owner.peers)?
                    && !driver.publish(event)
                {
                    return Ok(());
                }
                if prune {
                    let connected: BTreeSet<_> = owner
                        .session
                        .connected_peers()
                        .iter()
                        .filter_map(peer_id)
                        .collect();
                    owner
                        .peers
                        .retain(|id, _| owner.visible.contains(id) || connected.contains(id));
                }
            }
        }
    }
}
enum Callback {
    Found(PeerId, BTreeMap<String, String>),
    Lost(PeerId),
    State(PeerId, SessionState),
    Data(PeerId, Vec<u8>),
    Error(String),
    Overflow,
}
fn emit(events: &async_channel::Sender<Callback>, event: Callback) {
    if let Err(async_channel::TrySendError::Full(_)) = events.try_send(event) {
        let _ = events.force_send(Callback::Overflow);
    }
}
fn peer_id(peer: &PeerId) -> Option<u64> {
    u64::from_str_radix(peer.display_name().strip_prefix("NFM-")?, 16)
        .ok()
        .filter(|id| *id != 0)
}
fn translate(event: Callback, peers: &mut BTreeMap<u64, PeerId>) -> io::Result<Option<Event>> {
    Ok(match event {
        Callback::Overflow => return Err(io::Error::other("Nearby callback queue overflow")),
        Callback::Error(error) => return Err(io::Error::other(error)),
        Callback::Found(peer, properties) => {
            let Some(id) = peer_id(&peer) else {
                return Ok(None);
            };
            if validate_properties(&properties).is_err()
                || (!peers.contains_key(&id) && peers.len() >= MAX_DISCOVERED)
            {
                return Ok(None);
            }
            peers.insert(id, peer);
            Some(Event::Found {
                peer: id,
                properties,
            })
        }
        Callback::Lost(peer) => peer_id(&peer).map(Event::Lost),
        Callback::State(peer, state) => {
            let Some(id) = peer_id(&peer) else {
                return Ok(None);
            };
            match state {
                SessionState::Connected => {
                    peers.insert(id, peer);
                    Some(Event::Connected(id))
                }
                SessionState::NotConnected => Some(Event::Disconnected(id)),
                _ => None,
            }
        }
        Callback::Data(peer, bytes) => {
            // A native session can deliver its first bytes before its state callback.
            if let Some(id) = peer_id(&peer) {
                peers.insert(id, peer);
                Some(Event::Data { peer: id, bytes })
            } else {
                None
            }
        }
    })
}
fn validate_properties(props: &BTreeMap<String, String>) -> io::Result<()> {
    if props.len() > 8 || props.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>() > 512 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}
