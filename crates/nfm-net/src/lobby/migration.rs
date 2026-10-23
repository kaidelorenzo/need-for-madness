//! Graceful departure commits the final replica, then contributes the old
//! primary's vote to the same election used after a crash.
use super::{Channel, Endpoint, Frame, Result, host::Host, recovery::Replica};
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
        self.prepare_replica();
        let Some(replica) = self.primary.prepared.clone() else {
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
            messages.push_back(Frame::ReplicaPrepare(Box::new(replica.clone())));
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
        nfm_runtime::spawn(departure.run())?.detach();
        Ok(())
    }
}
impl Departing {
    async fn run(mut self) {
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut acks = BTreeSet::from([self.replica.primary.nonce]);
        let mut nominated = false;
        nfm_io::drive(
            || {
                if self.channels.is_empty() || Instant::now() >= deadline {
                    return std::ops::ControlFlow::Break(());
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
                            channel.queue(&frame)?;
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
                std::ops::ControlFlow::Continue(Duration::from_millis(100))
            },
            nfm_runtime::sleep,
        )
        .await;
    }
}
pub(super) fn send_departure(channels: Vec<(Channel, VecDeque<Frame>)>) -> Result<()> {
    nfm_runtime::spawn(deliver(channels))?.detach();
    Ok(())
}
pub(super) async fn deliver(mut channels: Vec<(Channel, VecDeque<Frame>)>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    nfm_io::drive(
        || {
            if channels.is_empty() || Instant::now() >= deadline {
                return std::ops::ControlFlow::Break(());
            }
            channels.retain_mut(|(channel, messages)| {
                // Drain inbound traffic before closing to avoid resetting a TCP
                // stream with unread acknowledgements and losing the final message.
                if channel.receive().is_err() || channel.flush().is_err() {
                    return false;
                }
                if channel.flushed()
                    && let Some(frame) = messages.pop_front()
                    && channel.queue(&frame).is_err()
                {
                    return false;
                }
                !channel.flushed() || !messages.is_empty()
            });
            std::ops::ControlFlow::Continue(Duration::from_millis(100))
        },
        nfm_runtime::sleep,
    )
    .await;
}
