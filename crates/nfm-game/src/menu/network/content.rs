//! Decode and index received content away from the menu's frame schedule.
use crate::menu::library::Library;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use nfm_content::RaceOptions;
use nfm_sim::roster::PlayerCount;

pub(super) type Prepared = Result<(Library, RaceOptions), String>;
pub(super) struct Pending(Task<Prepared>);

impl Pending {
    #[cfg(test)]
    pub(super) fn controlled() -> (Self, futures::channel::oneshot::Sender<Prepared>) {
        let (sender, receiver) = futures::channel::oneshot::channel();
        let task = AsyncComputeTaskPool::get().spawn(async move {
            receiver
                .await
                .unwrap_or_else(|_| Err("content preparation cancelled".into()))
        });
        (Self(task), sender)
    }
    pub(super) fn start(
        bytes: nfm_net::SharedContent,
        players: PlayerCount,
        mut library: Library,
    ) -> Self {
        Self(AsyncComputeTaskPool::get().spawn(async move {
            let options = nfm_content::manifest::Manifest::decode(&bytes, players)
                .and_then(|manifest| manifest.local_options())
                .map_err(|error| error.to_string())?;
            library
                .install_received(&options)
                .map_err(|error| error.to_string())?;
            Ok((library, options))
        }))
    }

    pub(super) fn poll(&mut self) -> Option<Prepared> {
        check_ready(&mut self.0)
    }
}
