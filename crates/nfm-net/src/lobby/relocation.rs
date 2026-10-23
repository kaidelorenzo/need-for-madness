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
    heard: Instant,
    sent: Instant,
}
enum Progress {
    Waiting,
    Accepted(View),
    Redirect(Destination, bool),
}
impl Relocation {
    fn poll(&mut self, local: u64) -> Result<Progress> {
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
            return Ok(Progress::Waiting);
        };
        let mut accepted = Progress::Waiting;
        let received = channel.received_bytes();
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
                    accepted = Progress::Accepted(view);
                }
                Frame::ServerRedirect {
                    destination,
                    rejoining,
                } => {
                    // Redirects supersede a View from the same fenced host.
                    return Ok(Progress::Redirect(destination, rejoining));
                }
                Frame::Heartbeat | Frame::Notice(_) => {}
                Frame::Rejected(reason) => return Err(Error::LobbyRejected(reason)),
                _ => return Err(Error::InvalidManifest),
            }
        }
        if channel.received_bytes() != received {
            self.heard = Instant::now();
        }
        if channel.closed || self.heard.elapsed() > Duration::from_secs(15) {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
        }
        if channel.flushed() && self.sent.elapsed() >= Duration::from_secs(2) {
            channel.queue(&Frame::Heartbeat)?;
            self.sent = Instant::now();
        }
        channel.flush()?;
        Ok(accepted)
    }
}
impl Guest {
    pub(super) fn relocate(&mut self, destination: Destination, rejoining: bool) -> Result<()> {
        if let Some(previous) = self.route
            && (previous.room_id != destination.room_id
                || previous.generation >= destination.generation)
        {
            return Ok(());
        }
        self.route = Some(destination);
        self.begin_relocation(destination, rejoining)
    }
    fn begin_relocation(&mut self, destination: Destination, rejoining: bool) -> Result<()> {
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
            heard: Instant::now(),
            sent: Instant::now(),
        });
        Ok(())
    }
    pub(super) fn poll_relocation(&mut self) -> Result<bool> {
        let Some(mut relocation) = self.relocation.take() else {
            return Ok(false);
        };
        // A source may learn a newer owner while this connection is still
        // trying an intermediate server. Read its routing updates first.
        let mut latest: Option<(Destination, bool)> = None;
        if let Some(channel) = &mut self.channel {
            if let Ok(frames) = channel.receive() {
                for frame in frames {
                    if let Frame::ServerRedirect {
                        destination,
                        rejoining,
                    } = frame
                        && self.route.is_none_or(|r| {
                            r.room_id == destination.room_id
                                && r.generation < destination.generation
                        })
                        && latest.is_none_or(|(r, _)| r.generation < destination.generation)
                    {
                        latest = Some((destination, rejoining));
                    }
                }
            }
            if channel.flushed() && self.sent.elapsed() >= Duration::from_secs(2) {
                let _ = channel.queue(&Frame::Heartbeat);
                self.sent = Instant::now();
            }
            let _ = channel.flush();
        }
        if let Some((destination, rejoining)) = latest {
            self.relocate(destination, rejoining)?;
            return Ok(true);
        }
        let accepted = match relocation.poll(self.endpoint.nonce) {
            Ok(accepted) => accepted,
            Err(Error::Io(_)) => {
                self.begin_relocation(relocation.destination, relocation.rejoining)?;
                return Ok(true);
            }
            Err(error) => return Err(error),
        };
        if let Progress::Redirect(destination, rejoining) = accepted {
            // A stale redirect must not discard a live attempt or create a loop.
            self.relocation = Some(relocation);
            self.relocate(destination, rejoining)?;
            return Ok(true);
        }
        if let Progress::Accepted(view) = accepted {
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
        Ok(true)
    }
}
