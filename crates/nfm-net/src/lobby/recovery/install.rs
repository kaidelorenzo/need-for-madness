use super::{Certificate, Replica};
use crate::lobby::{Error, Kind, Lobby, Result, Role, host::Host, rejoin::Reservation};
impl Lobby {
    pub(in crate::lobby) fn apply_recovery(&mut self) -> Result<()> {
        let Role::Guest(guest) = &mut self.role else {
            return Ok(());
        };
        let Some(certificate) = guest.recovery.decision.take() else {
            return Ok(());
        };
        let replica = guest
            .recovery
            .committed
            .as_ref()
            .ok_or(Error::MatchChanged)?;
        if !certificate.valid(replica) {
            return Err(Error::MatchChanged);
        }
        if certificate.leader.nonce != self.local {
            guest.redirect(certificate.leader.address)?;
            guest.recovery.active = false;
            self.host = certificate.leader.address;
            return Ok(());
        }
        let replica = guest.recovery.committed.take().unwrap();
        let listener = guest.recovery.standby.take().ok_or(Error::MatchChanged)?;
        let mut host = Host::with_listener(
            listener,
            guest.endpoint.address,
            Kind::Casual,
            replica.view.settings.clone(),
            self.local,
            guest.selection.clone(),
        )?;
        guest.identity.credential().clone_into(&mut host.secret);
        host.assets = guest.shared_cars();
        host.view = recovered_view(&replica, &certificate);
        host.primary.room = replica.room;
        host.primary.epoch = certificate.term;
        host.primary.verifiers = replica.verifiers.iter().copied().collect();
        let mut transitional = replica.clone();
        transitional.view = host.view.clone();
        transitional.primary = certificate.leader;
        transitional.epoch = certificate.term;
        transitional.key = transitional.digest();
        host.primary.committed = Some(transitional);
        host.primary.certificate = Some((replica.clone(), certificate.clone()));
        if let Some(payload) = &replica.payload {
            host.content = Some((payload.players, payload.bytes.clone()));
            host.transferred_content.clone_from(&host.content);
            if replica.frozen {
                host.manifest = Some(payload.bytes.clone());
            }
        }
        host.consumed = guest.consumed;
        host.recovery_join = true;
        for (id, verifier) in &replica.verifiers {
            if *id == self.local || *id == replica.primary.nonce {
                continue;
            }
            let member = host
                .view
                .members
                .iter()
                .enumerate()
                .find(|(_, m)| m.id == *id)
                .map(|(i, m)| (i, m.clone()));
            host.reservations
                .push(Reservation::verified(*id, *verifier, member));
        }
        self.host = certificate.leader.address;
        self.role = Role::Host(Box::new(host));
        Ok(())
    }
}
fn recovered_view(replica: &Replica, certificate: &Certificate) -> crate::lobby::View {
    let mut view = replica.view.clone();
    let failed = replica.primary.nonce;
    if replica.frozen {
        if view.members.iter().any(|m| m.id == failed) && !view.departed.contains(&failed) {
            view.departed.push(failed);
        }
    } else {
        view.members.retain(|m| m.id != failed);
        view.generation += 1;
        for m in &mut view.members {
            m.ready = false;
        }
    }
    view.spectators.retain(|id| *id != failed);
    if view.owner == failed {
        view.owner = certificate.leader.nonce;
    }
    view
}
