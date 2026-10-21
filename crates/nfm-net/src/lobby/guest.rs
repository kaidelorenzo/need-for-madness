use super::{Channel, Endpoint, Error, Frame, Kind, Result, View};
use nfm_sim::player::PlayerSelection;
use std::{net::SocketAddr, time::Instant};
use std::{thread::JoinHandle, time::Duration};
pub(super) struct Guest {
    connecting: Option<JoinHandle<Result<Channel>>>,
    channel: Option<Channel>,
    endpoint: Endpoint,
    selection: PlayerSelection,
    pub view: Option<View>,
    pending: Option<(PlayerSelection, bool, u64)>,
    commit: Option<(View, Vec<u8>)>,
    heard: Instant,
    sent: Instant,
    consumed: bool,
    pub returning: bool,
    assets: std::collections::BTreeMap<String, String>,
    shared: std::collections::BTreeSet<String>,
}
impl Guest {
    pub fn new(host: SocketAddr, endpoint: Endpoint, selection: PlayerSelection) -> Result<Self> {
        Ok(Self {
            connecting: Some(Channel::connect(host)?),
            channel: None,
            endpoint,
            selection,
            view: None,
            pending: None,
            commit: None,
            heard: Instant::now(),
            sent: Instant::now(),
            consumed: false,
            returning: false,
            assets: std::collections::BTreeMap::default(),
            shared: std::collections::BTreeSet::default(),
        })
    }
    pub fn resume(&mut self, endpoint: Endpoint) -> Result<()> {
        self.endpoint = endpoint;
        self.consumed = false;
        self.commit = None;
        self.pending = None;
        self.returning = false;
        self.heard = Instant::now();
        self.sent = self.heard;
        self.channel
            .as_mut()
            .ok_or(Error::MatchChanged)?
            .queue(&Frame::Endpoint(endpoint))?;
        Ok(())
    }
    pub fn share_car(&mut self, key: String, source: String) -> Result<()> {
        if self.commit.is_some() || self.assets.len() >= 16 {
            return Err(Error::MatchChanged);
        }
        if self.shared.insert(key.clone()) {
            self.assets.insert(key, source);
        }
        Ok(())
    }
    pub fn select(&mut self, selection: PlayerSelection, ready: bool) -> Result<()> {
        if self.commit.is_some() {
            return Err(Error::MatchChanged);
        }
        let view = self
            .view
            .as_ref()
            .ok_or(Error::Setup("still connecting to lobby"))?;
        self.pending = Some((selection, ready, view.generation));
        Ok(())
    }
    pub fn poll(&mut self, now: Instant) -> Result<()> {
        if self
            .connecting
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
        {
            let mut channel = self
                .connecting
                .take()
                .ok_or(Error::MatchChanged)?
                .join()
                .map_err(|_| Error::Setup("lobby connection worker failed"))??;
            channel.queue(&Frame::Hello {
                endpoint: self.endpoint,
                selection: self.selection.clone(),
            })?;
            self.channel = Some(channel);
        }
        let Some(channel) = &mut self.channel else {
            return Ok(());
        };
        let received = channel.received_bytes();
        let frames = channel.receive()?;
        if channel.received_bytes() != received {
            self.heard = now;
        }
        for frame in frames {
            match frame {
                Frame::View(view) if self.commit.is_none() => {
                    view.validate(self.endpoint.nonce)?;
                    self.view = Some(view);
                }
                Frame::Start { view, manifest } if self.commit.is_none() => {
                    view.validate(self.endpoint.nonce)?;
                    if !view.can_start() || (view.kind == Kind::Casual && manifest.is_empty()) {
                        return Err(Error::MatchChanged);
                    }
                    channel.queue(&Frame::Ack(view.generation))?;
                    self.view = Some(view.clone());
                    self.commit = Some((view, manifest));
                    self.pending = None;
                }
                Frame::Heartbeat => {}
                Frame::Return(generation)
                    if self.consumed
                        && self
                            .view
                            .as_ref()
                            .is_some_and(|view| view.generation == generation) =>
                {
                    self.returning = true;
                }
                _ => return Err(Error::Setup("unexpected lobby response")),
            }
        }
        if channel.closed || now.saturating_duration_since(self.heard) > Duration::from_secs(15) {
            return Err(Error::Setup("lobby host disconnected or timed out"));
        }
        if channel.flushed() && self.commit.is_none() {
            if let Some((key, source)) = self.assets.pop_first() {
                channel.queue(&Frame::Asset { key, source })?;
                self.sent = now;
            } else if let Some((selection, ready, generation)) = self.pending.take() {
                channel.queue(&Frame::Change {
                    selection,
                    ready,
                    generation,
                })?;
                self.sent = now;
            } else if now.saturating_duration_since(self.sent) >= Duration::from_secs(2) {
                channel.queue(&Frame::Heartbeat)?;
                self.sent = now;
            }
        }
        channel.flush()
    }
    pub fn take_commit(&mut self) -> Option<(View, Vec<u8>)> {
        if self.consumed || !self.channel.as_ref()?.flushed() {
            return None;
        }
        let commit = self.commit.take()?;
        self.consumed = true;
        Some(commit)
    }
}
