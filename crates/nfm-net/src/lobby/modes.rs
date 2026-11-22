//! Waiting-room roles are independent of TCP listener ownership and gameplay slots.
use super::{Endpoint, Error, Frame, Lobby, Member, PlayerSelection, Result, Role, host::Host};
impl Host {
    pub(super) fn change_mode(
        &mut self,
        mut endpoint: Endpoint,
        selection: PlayerSelection,
        spectating: bool,
    ) -> Result<()> {
        if self.manifest.is_some() {
            return Err(Error::Setup("change roles between races"));
        }
        selection.validate().map_err(|_| Error::InvalidManifest)?;
        let id = endpoint.nonce;
        let was_spectating = self.view.spectators.contains(&id);
        if !was_spectating && !self.view.members.iter().any(|m| m.id == id) {
            return Err(Error::MatchChanged);
        }
        if was_spectating == spectating {
            return Ok(());
        }
        if spectating {
            if self.view.spectators.len() >= 32 {
                return Err(Error::Setup("spectator capacity reached"));
            }
            self.view.members.retain(|m| m.id != id);
            self.view.spectators.push(id);
            self.succeed(id)?;
        } else {
            if self.view.members.len()
                + self
                    .reservations
                    .iter()
                    .filter(|r| r.consumes_capacity(&self.view.members))
                    .count()
                >= self.view.settings.capacity.get()
            {
                return Err(Error::Setup(
                    "room is full or slots are reserved for reconnecting players",
                ));
            }
            if (endpoint.address.is_unspecified() || endpoint.address.native())
                && let Some(guest) = self.guests.iter().find(|g| g.id == Some(id))
            {
                endpoint.address = endpoint.address.observed(guest.source)?;
            }
            if self
                .view
                .members
                .iter()
                .any(|m| m.address == endpoint.address)
            {
                return Err(Error::MatchChanged);
            }
            self.view.spectators.retain(|old| *old != id);
            self.view.members.push(Member {
                id,
                address: endpoint.address,
                selection,
                ready: false,
            });
            if self.view.owner == 0 {
                self.view.owner = id;
            }
        }
        if let Some(guest) = self.guests.iter_mut().find(|g| g.id == Some(id)) {
            guest.spectating = spectating;
        }
        if !spectating
            && self.view.owner == id
            && let Some((players, manifest)) = self.content.clone()
        {
            self.transfer_host(id, players, manifest)?;
        }
        self.changed(true);
        Ok(())
    }
    pub(super) fn succeed(&mut self, departing: u64) -> Result<()> {
        if self.view.owner != departing {
            return Ok(());
        }
        let next = self
            .view
            .members
            .iter()
            .find(|m| {
                m.id != departing
                    && !self.view.departed.contains(&m.id)
                    && (self.local == Some(m.id)
                        || self
                            .guests
                            .iter()
                            .any(|g| g.id == Some(m.id) && !g.spectating))
            })
            .map(|m| m.id);
        self.view.owner = next.unwrap_or(0);
        if self.manifest.is_none() {
            if let (Some(id), Some((players, manifest))) = (next, self.content.clone()) {
                self.transfer_host(id, players, manifest)?;
            }
        } else if self.consumed && self.view.kind != super::Kind::Casual {
            self.return_to_lobby()?;
        }
        self.changed(false);
        Ok(())
    }
    pub(super) fn publish_state(&mut self, frame: u32, state: Vec<u8>) {
        if state.len() > crate::protocol::MAX_MANIFEST_BYTES {
            return;
        }
        let frame = if frame == 0 {
            self.state.as_ref().map_or(1, |(f, _)| f.wrapping_add(1))
        } else {
            frame
        };
        if self
            .local
            .is_some_and(|id| self.view.spectators.contains(&id))
        {
            self.local_state = Some(state.clone());
        }
        self.state = Some((frame, state));
    }
}
impl Lobby {
    /// Change between driving and spectating before a race. Readiness is reset.
    /// # Errors
    /// Rejects frozen races, invalid choices or full destination roles.
    pub fn set_spectating(&mut self, spectating: bool, selection: PlayerSelection) -> Result<()> {
        let endpoint = Endpoint {
            address: self.local_addr()?,
            nonce: self.local,
        };
        match &mut self.role {
            Role::Host(h) => h.change_mode(endpoint, selection, spectating),
            Role::Guest(g) => g.change_mode(endpoint, selection, spectating),
        }
    }
    /// Keep race options and custom assets available for automatic owner succession.
    /// # Errors
    /// Rejects non-owners and oversized bundles.
    pub fn cache_content(&mut self, manifest: impl Into<crate::SharedContent>) -> Result<()> {
        let manifest = manifest.into();
        if !self.is_host() || manifest.len() > crate::protocol::MAX_MANIFEST_BYTES {
            return Err(Error::MatchChanged);
        }
        let players = self.view().ok_or(Error::MatchChanged)?.players()?;
        match &mut self.role {
            Role::Host(h) => {
                h.content = Some((players, manifest));
                h.primary.dirty = true;
            }
            Role::Guest(g) => g.request(Frame::CacheContent { players, manifest })?,
        }
        Ok(())
    }
    /// Nonfatal waiting-room feedback, such as a role whose capacity was filled.
    pub fn take_notice(&mut self) -> Option<String> {
        match &mut self.role {
            Role::Guest(g) => g.notice.take(),
            Role::Host(_) => None,
        }
    }
}
