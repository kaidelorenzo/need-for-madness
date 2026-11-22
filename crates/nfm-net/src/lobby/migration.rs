//! Graceful departure commits the final replica, then contributes the old
//! primary's vote to the same election used after a crash.
use super::{Channel, Endpoint, Frame, Result, host::Host, recovery::Replica};
use nfm_io::Ready;
use std::{
    collections::{BTreeSet, VecDeque},
    time::{Duration, Instant},
};
struct Departing {
    channels: Vec<(u64, Channel, VecDeque<Frame>)>,
    replica: Replica,
    old_voters: Vec<u64>,
    candidate: Endpoint,
    secret: String,
}
impl Host {
    pub(super) fn depart(&mut self) -> Result<()> {
        let Some(local) = self.local else {
            return Ok(());
        };
        if self.view.kind != super::Kind::Casual {
            return Ok(());
        }
        let Some(next) = self
            .view
            .members
            .iter()
            .find(|m| {
                m.id != local
                    && !self.view.departed.contains(&m.id)
                    && self.guests.iter().any(|g| g.id == Some(m.id))
            })
            .cloned()
        else {
            return Ok(());
        };
        if !self.has_quorum() {
            self.guests.clear();
            return Ok(());
        }
        let Some(replica) = self.replica_snapshot() else {
            return Ok(());
        };
        let old_voters = self.primary.committed.as_ref().map_or_else(Vec::new, |r| {
            r.view
                .members
                .iter()
                .filter(|m| r.voter(m.id))
                .map(|m| m.id)
                .collect()
        });
        let mut channels = Vec::new();
        for guest in std::mem::take(&mut self.guests) {
            let Some(id) = guest.id else {
                continue;
            };
            let mut messages = VecDeque::new();
            for (key, source) in &self.assets {
                messages.push_back(Frame::Asset {
                    key: key.clone(),
                    source: source.clone(),
                });
            }
            channels.push((id, guest.channel, messages));
        }
        let departure = Departing {
            channels,
            replica,
            old_voters,
            candidate: Endpoint {
                nonce: next.id,
                address: next.address,
            },
            secret: self.secret.clone(),
        };
        nfm_runtime::spawn(departure.run())?.forget();
        Ok(())
    }
}
impl Departing {
    async fn run(mut self) {
        let replica = self.replica.clone();
        let Ok(task) = nfm_runtime::spawn_blocking(move || {
            let mut replica = replica;
            replica.key = replica.digest();
            replica
        }) else {
            return;
        };
        let Ok(replica) = task.await else {
            return;
        };
        self.replica = replica;
        for (_, _, messages) in &mut self.channels {
            messages.push_back(Frame::ReplicaPrepare(Box::new(self.replica.clone())));
        }
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut acks = BTreeSet::from([self.replica.primary.nonce]);
        let mut nominated = false;
        loop {
            if self.channels.is_empty() || Instant::now() >= deadline {
                return;
            }
            self.channels.retain_mut(|(id, channel, messages)| {
                let result = (|| -> Result<()> {
                    for frame in channel.receive()? {
                        if let Frame::ReplicaAck(key) = frame
                            && key == self.replica.id()
                        {
                            acks.insert(*id);
                        }
                    }
                    channel.flush()?;
                    if channel.flushed()
                        && let Some(frame) = messages.pop_front()
                    {
                        let size = frame.payload_size();
                        channel.queue_sized(size, move || frame)?;
                    }
                    Ok(())
                })();
                result.is_ok()
                    && !channel.closed
                    && (!nominated || !channel.flushed() || !messages.is_empty())
            });
            if !nominated
                && self
                    .replica
                    .view
                    .members
                    .iter()
                    .filter(|m| self.replica.voter(m.id))
                    .all(|m| acks.contains(&m.id))
                && (self.old_voters.is_empty()
                    || self
                        .old_voters
                        .iter()
                        .filter(|id| acks.contains(id))
                        .count()
                        > self.old_voters.len() / 2)
            {
                nominated = true;
                for (id, _, messages) in &mut self.channels {
                    messages.push_back(Frame::ReplicaCommit(self.replica.id()));
                    messages.push_back(Frame::Nominate {
                        base: self.replica.id(),
                        term: self.replica.epoch + 1,
                        candidate: self.candidate,
                        credential: (*id == self.candidate.nonce).then(|| self.secret.clone()),
                    });
                }
            }
            if self.channels.is_empty() {
                return;
            }
            let activity = futures::future::poll_fn(|cx| {
                let mut ready = false;
                for (_, channel, messages) in &mut self.channels {
                    ready |= (!messages.is_empty() && channel.flushed())
                        || channel.poll_ready(cx).is_ready();
                }
                if ready {
                    std::task::Poll::Ready(())
                } else {
                    std::task::Poll::Pending
                }
            });
            let timer = nfm_runtime::sleep(deadline.saturating_duration_since(Instant::now()));
            futures::pin_mut!(activity, timer);
            let _ = futures::future::select(activity, timer).await;
            nfm_runtime::yield_now().await;
        }
    }
}
pub(super) fn send_departure(channels: Vec<(Channel, VecDeque<Frame>)>) -> Result<()> {
    nfm_runtime::spawn(deliver(channels))?.forget();
    Ok(())
}
pub(super) async fn deliver(mut channels: Vec<(Channel, VecDeque<Frame>)>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if channels.is_empty() || Instant::now() >= deadline {
            return;
        }
        channels.retain_mut(|(channel, messages)| {
            // Drain inbound traffic before closing to avoid resetting a TCP
            // stream with unread acknowledgements and losing the final message.
            if channel.receive().is_err() || channel.flush().is_err() {
                return false;
            }
            if channel.flushed()
                && let Some(frame) = messages.pop_front()
                && channel
                    .queue_sized(frame.payload_size(), move || frame)
                    .is_err()
            {
                return false;
            }
            !channel.flushed() || !messages.is_empty()
        });
        if channels.is_empty() {
            return;
        }
        let activity = futures::future::poll_fn(|cx| {
            let mut ready = false;
            for (channel, messages) in &mut channels {
                ready |= (!messages.is_empty() && channel.flushed())
                    || channel.poll_ready(cx).is_ready();
            }
            if ready {
                std::task::Poll::Ready(())
            } else {
                std::task::Poll::Pending
            }
        });
        let timer = nfm_runtime::sleep(deadline.saturating_duration_since(Instant::now()));
        futures::pin_mut!(activity, timer);
        let _ = futures::future::select(activity, timer).await;
        nfm_runtime::yield_now().await;
    }
}
