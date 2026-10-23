//! Connect to the replacement before retiring the source control connection.
use super::{
    Channel, Error, Frame, Result, View,
    guest::{Guest, Identity},
    transfer::Destination,
};
use std::{
    collections::BTreeMap,
    thread::JoinHandle,
    time::{Duration, Instant},
};
pub(super) struct Relocation {
    destination: Destination,
    rejoining: bool,
    worker: Option<JoinHandle<Result<Channel>>>,
    channel: Option<Channel>,
    assets: BTreeMap<String, String>,
}
impl Relocation {
    fn poll(&mut self, local: u64) -> Result<Option<View>> {
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            self.channel = Some(
                self.worker
                    .take()
                    .ok_or(Error::MatchChanged)?
                    .join()
                    .map_err(|_| Error::MatchChanged)??,
            );
        }
        let Some(channel) = &mut self.channel else {
            return Ok(None);
        };
        let mut accepted = None;
        for frame in channel.receive()? {
            match frame {
                Frame::Asset { key, source } => {
                    if super::shared_car_key(&source)? != key {
                        return Err(Error::InvalidManifest);
                    }
                    self.assets.insert(key, source);
                }
                Frame::View(view) => {
                    view.validate(local)?;
                    accepted = Some(view);
                }
                Frame::Heartbeat => {}
                Frame::Rejected(reason) => return Err(Error::LobbyRejected(reason)),
                _ => return Err(Error::InvalidManifest),
            }
        }
        if channel.closed {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
        }
        channel.flush()?;
        Ok(accepted)
    }
}
impl Guest {
    pub(super) fn relocate(&mut self, destination: Destination, rejoining: bool) -> Result<()> {
        if self.relocation.is_some() {
            return Ok(());
        }
        let endpoint = self.endpoint;
        let selection = self.selection.clone();
        let key = self.key.clone();
        let credential = self.identity.credential().to_owned();
        let spectating = self.spectating;
        let connecting = Channel::connect_retry(destination.room)?;
        let worker = std::thread::spawn(move || {
            let mut channel = connecting.join().map_err(|_| Error::MatchChanged)??;
            channel.queue(&Frame::Hello {
                endpoint,
                selection,
                spectating,
                key,
                credential,
                rejoining,
            })?;
            Ok(channel)
        });
        self.relocation = Some(Relocation {
            destination,
            rejoining,
            worker: Some(worker),
            channel: None,
            assets: BTreeMap::new(),
        });
        Ok(())
    }
    pub(super) fn poll_relocation(&mut self) -> Result<bool> {
        let Some(mut relocation) = self.relocation.take() else {
            return Ok(false);
        };
        let accepted = match relocation.poll(self.endpoint.nonce) {
            Ok(accepted) => accepted,
            Err(Error::Io(_)) => {
                self.relocate(relocation.destination, relocation.rejoining)?;
                return Ok(true);
            }
            Err(error) => return Err(error),
        };
        if let Some(view) = accepted {
            self.channel = relocation.channel.take();
            self.connecting = None;
            self.directory = Some(relocation.destination.server);
            self.relocated = Some(relocation.destination.room);
            self.identity = Identity::Rejoin(self.identity.credential().to_owned());
            self.spectating = view.spectators.contains(&self.endpoint.nonce);
            if let Some(member) = view.members.iter().find(|m| m.id == self.endpoint.nonce) {
                self.selection.clone_from(&member.selection);
            }
            self.received_assets.extend(relocation.assets);
            self.view = Some(view);
            self.pending = None;
            self.commit = None;
            self.settings_pending = None;
            self.visibility_pending = None;
            self.requests.clear();
            self.heard = Instant::now();
            self.sent = self.heard;
            return Ok(false);
        }
        self.relocation = Some(relocation);
        // Keep the source alive until the replacement has accepted this identity.
        if let Some(channel) = &mut self.channel {
            let _ = channel.receive();
            if channel.flushed() && self.sent.elapsed() >= Duration::from_secs(2) {
                channel.queue(&Frame::Heartbeat)?;
                self.sent = Instant::now();
            }
            let _ = channel.flush();
        }
        Ok(true)
    }
}
