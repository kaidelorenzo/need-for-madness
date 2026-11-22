//! Prepare host operations off-thread, committing only against the same room view.
use super::{NetworkMenu, cache};
use bevy::tasks::{Task, futures::check_ready};
use nfm_content::RaceOptions;
use nfm_sim::player::PlayerSelection;

#[derive(Clone)]
pub(super) enum Kind {
    Start,
    Transfer(u64),
    Role {
        spectating: bool,
        player: PlayerSelection,
        source: Option<String>,
    },
    Leave,
}

pub(super) struct Pending {
    view: nfm_net::lobby::View,
    kind: Kind,
    defaults: RaceOptions,
    task: Option<Task<Result<nfm_net::SharedContent, String>>>,
}

impl Pending {
    pub(super) fn leaving(&self) -> bool {
        matches!(self.kind, Kind::Leave)
    }
    pub(super) fn wait_for_content(&mut self) {
        self.task = None;
    }
}

impl NetworkMenu {
    #[cfg(test)]
    pub(in crate::menu) fn hold_transfer_for_test(
        &mut self,
        target: u64,
        defaults: RaceOptions,
    ) -> futures::channel::oneshot::Sender<Result<nfm_net::SharedContent, String>> {
        let view = self.lobby.as_ref().unwrap().view().unwrap().clone();
        let (sender, receiver) = futures::channel::oneshot::channel();
        let task = bevy::tasks::AsyncComputeTaskPool::get().spawn(async move {
            receiver
                .await
                .unwrap_or_else(|_| Err("preparation cancelled".into()))
        });
        self.operation = Some(Pending {
            view,
            kind: Kind::Transfer(target),
            defaults,
            task: Some(task),
        });
        sender
    }
    /// Returns true if the operation completed immediately, false while preparing.
    pub(super) fn request_operation(
        &mut self,
        kind: Kind,
        defaults: &RaceOptions,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        if self.operation.is_some() {
            return Err("Please wait for the room operation to finish".into());
        }
        let lobby = self.lobby.as_ref().ok_or("lobby is not connected")?;
        if !lobby.is_host() {
            return Err("room host changed while preparing the operation".into());
        }
        let view = lobby.view().ok_or("lobby is still connecting")?.clone();
        if self.received.is_some() {
            self.operation = Some(Pending {
                view,
                kind,
                defaults: defaults.clone(),
                task: None,
            });
            return Ok(false);
        }
        if !matches!(kind, Kind::Start)
            && self.cached_view.as_ref() == Some(&view)
            && let Some(bytes) = self.cached_manifest.clone()
        {
            self.apply_operation(kind, bytes)?;
            return Ok(true);
        }
        let task = if !matches!(kind, Kind::Start)
            && self
                .cache
                .as_ref()
                .is_some_and(|pending| pending.view == view)
        {
            self.cache.take().unwrap().task
        } else {
            cache::build(
                view.clone(),
                self.host_options.clone(),
                self.content_root.clone(),
                defaults.clone(),
                lobby.shared_cars(),
            )
        };
        self.operation = Some(Pending {
            view,
            kind,
            defaults: defaults.clone(),
            task: Some(task),
        });
        Ok(false)
    }

    /// Returns true after a deferred room departure.
    pub(super) fn poll_operation(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        if self.operation.is_none() {
            return Ok(false);
        }
        let lobby = self.lobby.as_ref().ok_or("lobby is no longer connected")?;
        if lobby.view().is_none() {
            return Ok(false);
        }
        if !lobby.is_host() {
            let pending = self.operation.take().unwrap();
            return match pending.kind {
                Kind::Leave => {
                    let _ = self.lobby.as_mut().unwrap().leave();
                    self.clear_lobby();
                    Ok(true)
                }
                Kind::Role {
                    spectating,
                    player,
                    source,
                } => {
                    let lobby = self.lobby.as_mut().unwrap();
                    if let Some(source) = source {
                        lobby.share_car(source)?;
                    }
                    lobby.set_spectating(spectating, player)?;
                    Ok(false)
                }
                Kind::Start | Kind::Transfer(_) => {
                    Err("room host changed while preparing the operation".into())
                }
            };
        }
        let pending = self.operation.as_mut().unwrap();
        if pending.task.is_none() {
            if self.received.is_some() {
                return Ok(false);
            }
            let pending = self.operation.take().unwrap();
            let leaving = matches!(pending.kind, Kind::Leave);
            return Ok(self.request_operation(pending.kind, &pending.defaults)? && leaving);
        }
        let Some(result) = check_ready(pending.task.as_mut().unwrap()) else {
            return Ok(false);
        };
        let pending = self.operation.take().unwrap();
        let lobby = self.lobby.as_ref().ok_or("lobby is no longer connected")?;
        let view = lobby.view().ok_or("lobby is still connecting")?;
        if *view != pending.view {
            // Content and roster may have changed while the worker ran. Rebuild
            // from the new snapshot, preserving the originally chosen race seed.
            let leaving = matches!(pending.kind, Kind::Leave);
            return Ok(self.request_operation(pending.kind, &pending.defaults)? && leaving);
        }
        let leaving = matches!(pending.kind, Kind::Leave);
        self.apply_operation(pending.kind, result.map_err(std::io::Error::other)?)?;
        Ok(leaving)
    }

    fn apply_operation(
        &mut self,
        kind: Kind,
        bytes: nfm_net::SharedContent,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let lobby = self.lobby.as_mut().ok_or("lobby is not connected")?;
        match kind {
            Kind::Start => lobby.start(bytes)?,
            Kind::Transfer(target) => lobby.transfer_host(target, bytes)?,
            Kind::Role {
                spectating,
                player,
                source,
            } => {
                lobby.cache_content(bytes)?;
                if let Some(source) = source {
                    lobby.share_car(source)?;
                }
                lobby.set_spectating(spectating, player)?;
            }
            Kind::Leave => {
                let _ = lobby.cache_content(bytes);
                let _ = lobby.leave();
                self.clear_lobby();
            }
        }
        Ok(())
    }
}
