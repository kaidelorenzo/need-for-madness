use super::{
    Ballot, Certificate, Channel, Endpoint, Error, Frame, Recovery, Replica, Request, Result,
};
use futures::FutureExt;
use std::{
    io,
    time::{Duration, Instant},
};
pub(super) struct Outbound {
    worker: Option<nfm_runtime::Task<Result<Channel>>>,
    channel: Option<Channel>,
    sent: bool,
}
impl Recovery {
    pub fn nominate(
        &mut self,
        local: u64,
        base: [u8; 32],
        term: u64,
        candidate: Endpoint,
        credential: Option<&str>,
        now: Instant,
    ) -> Result<()> {
        let replica = self
            .committed
            .as_ref()
            .filter(|r| r.id() == base)
            .ok_or(Error::MatchChanged)?;
        if term <= replica.epoch
            || !replica.voter(candidate.nonce)
            || !replica
                .view
                .members
                .iter()
                .any(|m| m.id == candidate.nonce && m.address == candidate.address)
        {
            return Err(Error::MatchChanged);
        }
        if term < self.ballot.term
            || (term == self.ballot.term
                && self.ballot.vote.is_some_and(|id| id != candidate.nonce))
        {
            return Ok(());
        }
        self.active = true;
        self.ballot.term = term;
        self.ballot.vote = Some(candidate.nonce);
        self.ballot.grants.clear();
        self.next_election = Some(now + Duration::from_secs(2));
        if candidate.nonce == local {
            if !credential.is_some_and(|c| replica.auth(replica.primary.nonce, c)) {
                return Err(Error::InvalidManifest);
            }
            self.ballot.grants.insert(local);
            if replica.voter(replica.primary.nonce) {
                self.ballot.grants.insert(replica.primary.nonce);
            }
            self.outgoing.clear();
            for member in &replica.view.members {
                if member.id == local || member.id == replica.primary.nonce {
                    continue;
                }
                self.outgoing.push(Outbound {
                    worker: Some(Channel::connect_on(
                        self.network.clone(),
                        member.address,
                        false,
                    )?),
                    channel: None,
                    sent: false,
                });
            }
        }
        Ok(())
    }
    pub fn poll(&mut self, local: u64, credential: &str, now: Instant) -> Result<()> {
        self.accept(now)?;
        self.receive(local, credential, now);
        if !self.active || self.decision.is_some() {
            return Ok(());
        }
        if self.next_election.is_none_or(|time| now >= time) {
            self.campaign(local, now)?;
        }
        self.poll_votes(local, credential)?;
        if let Some(replica) = &self.committed
            && let Some(member) = replica.view.members.iter().find(|m| m.id == local)
            && let Some(certificate) = self.ballot.certificate(
                replica,
                Endpoint {
                    nonce: local,
                    address: member.address,
                },
            )
        {
            let request = Request {
                base: replica.id(),
                term: certificate.term,
                candidate: certificate.leader,
                credential: credential.to_owned(),
            };
            broadcast(
                std::mem::take(&mut self.outgoing),
                request,
                certificate.clone(),
            )?;
            self.decision = Some(certificate);
        }
        Ok(())
    }
    fn accept(&mut self, now: Instant) -> Result<()> {
        let Some(listener) = &mut self.standby else {
            return Ok(());
        };
        for _ in 0..32 {
            match listener.accept() {
                Ok((stream, _)) if self.incoming.len() < 288 => {
                    self.incoming.push((Channel::new(stream), now, None));
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }
    fn receive(&mut self, local: u64, credential: &str, now: Instant) {
        let mut incoming = std::mem::take(&mut self.incoming);
        incoming.retain_mut(|(channel, heard, authenticated)| {
            let result = (|| -> Result<()> {
                for frame in channel.receive()? {
                    *heard = now;
                    match frame {
                        Frame::ElectionRequest(request) => {
                            // A committed update may have reached the candidate just
                            // before the primary vanished, after everyone prepared it.
                            if self.active
                                && self.prepared.as_ref().is_some_and(|r| {
                                    r.id() == request.base
                                        && r.auth(request.candidate.nonce, &request.credential)
                                })
                            {
                                self.committed = self.prepared.take();
                            }
                            if !self.committed.as_ref().is_some_and(|r| {
                                r.auth(request.candidate.nonce, &request.credential)
                            }) {
                                return Err(Error::InvalidManifest);
                            }
                            *authenticated = Some(request.candidate.nonce);
                            let granted = self
                                .committed
                                .as_ref()
                                .is_some_and(|r| self.active && self.ballot.grant(&request, r));
                            channel.queue(&Frame::ElectionVote {
                                base: request.base,
                                term: request.term,
                                voter: local,
                                credential: credential.to_owned(),
                                granted,
                            })?;
                        }
                        Frame::ElectionCommit(certificate) => {
                            if certificate.term < self.ballot.term {
                                continue;
                            }
                            if *authenticated == Some(certificate.leader.nonce)
                                && self
                                    .committed
                                    .as_ref()
                                    .is_some_and(|r| certificate.valid(r))
                            {
                                self.decision = Some(certificate);
                            } else {
                                return Err(Error::MatchChanged);
                            }
                        }
                        _ => return Err(Error::InvalidManifest),
                    }
                }
                channel.flush()
            })();
            result.is_ok()
                && !channel.closed
                && now.saturating_duration_since(*heard) < Duration::from_secs(10)
        });
        self.incoming = incoming;
    }
    fn campaign(&mut self, local: u64, now: Instant) -> Result<()> {
        self.next_election = Some(now + Duration::from_secs(2));
        let Some(replica) = &self.committed else {
            return Ok(());
        };
        let candidates: Vec<_> = replica
            .view
            .members
            .iter()
            .filter(|m| m.id != replica.primary.nonce && !replica.view.departed.contains(&m.id))
            .collect();
        if candidates.is_empty() {
            return Ok(());
        }
        if !replica.voter(local) {
            self.outgoing.clear();
            for member in &candidates {
                self.outgoing.push(Outbound {
                    worker: Some(Channel::connect_on(
                        self.network.clone(),
                        member.address,
                        false,
                    )?),
                    channel: None,
                    sent: false,
                });
            }
            return Ok(());
        }
        let term = self.ballot.term.max(replica.epoch) + 1;
        self.ballot.term = term;
        self.ballot.vote = None;
        self.ballot.grants.clear();
        self.outgoing.clear();
        let index = usize::try_from(
            (term - replica.epoch - 1) % u64::try_from(candidates.len()).expect("bounded roster"),
        )
        .expect("bounded roster");
        if candidates[index].id != local {
            return Ok(());
        }
        self.ballot.vote = Some(local);
        self.ballot.grants.insert(local);
        for member in &replica.view.members {
            if member.id == local || member.id == replica.primary.nonce {
                continue;
            }
            self.outgoing.push(Outbound {
                worker: Some(Channel::connect_on(
                    self.network.clone(),
                    member.address,
                    false,
                )?),
                channel: None,
                sent: false,
            });
        }
        Ok(())
    }
    fn poll_votes(&mut self, local: u64, credential: &str) -> Result<()> {
        let Some(replica) = &self.committed else {
            return Ok(());
        };
        let address = replica
            .view
            .members
            .iter()
            .find(|m| m.id == local)
            .map_or_else(
                || {
                    self.standby
                        .as_ref()
                        .ok_or(Error::MatchChanged)?
                        .local_addr()
                        .map_err(Error::from)
                },
                |member| Ok(member.address),
            )?;
        let request = Request {
            base: replica.id(),
            term: self.ballot.term.max(replica.epoch + 1),
            candidate: Endpoint {
                nonce: local,
                address,
            },
            credential: credential.to_owned(),
        };
        for outgoing in &mut self.outgoing {
            match poll_vote(outgoing, &request, replica, &mut self.ballot) {
                Ok(Some(certificate)) => self.decision = Some(certificate),
                Ok(None) => {}
                Err(_) => {
                    outgoing.channel = None;
                    outgoing.worker = None;
                }
            }
        }
        Ok(())
    }
}
fn poll_vote(
    outgoing: &mut Outbound,
    request: &Request,
    replica: &Replica,
    ballot: &mut Ballot,
) -> Result<Option<Certificate>> {
    if let Some(result) = outgoing.worker.as_mut().and_then(FutureExt::now_or_never) {
        outgoing.worker = None;
        outgoing.channel = Some(result?);
    }
    let Some(channel) = &mut outgoing.channel else {
        return Ok(None);
    };
    if !outgoing.sent {
        channel.queue(&Frame::ElectionRequest(request.clone()))?;
        outgoing.sent = true;
    }
    channel.flush()?;
    for frame in channel.receive()? {
        match frame {
            Frame::ElectionVote {
                base,
                term,
                voter,
                credential,
                granted,
            } if base == request.base
                && term == ballot.term
                && replica.voter(voter)
                && replica.auth(voter, &credential) =>
            {
                if granted {
                    ballot.grants.insert(voter);
                }
            }
            Frame::ElectionCommit(certificate) if certificate.term < ballot.term => {}
            Frame::ElectionCommit(certificate) if certificate.valid(replica) => {
                // The caller will discover an already elected primary on its
                // next probe; do not manufacture a competing vote here.
                return Ok(Some(certificate));
            }
            _ => return Err(Error::InvalidManifest),
        }
    }
    Ok(None)
}

fn broadcast(outgoing: Vec<Outbound>, request: Request, certificate: Certificate) -> Result<()> {
    nfm_runtime::spawn(async move {
        let pending = outgoing.into_iter().map(|mut connection| {
            let request = request.clone();
            let certificate = certificate.clone();
            async move {
                let channel = if let Some(channel) = connection.channel.take() {
                    Some(channel)
                } else if let Some(worker) = connection.worker.take() {
                    worker.await.ok()
                } else {
                    None
                };
                channel.map(|channel| {
                    let mut messages = std::collections::VecDeque::new();
                    if !connection.sent {
                        messages.push_back(Frame::ElectionRequest(request));
                    }
                    messages.push_back(Frame::ElectionCommit(certificate));
                    (channel, messages)
                })
            }
        });
        let channels = futures::future::join_all(pending)
            .await
            .into_iter()
            .flatten()
            .collect();
        super::super::migration::deliver(channels).await;
    })?
    .forget();
    Ok(())
}
