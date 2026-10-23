//! Package succession assets off the UI thread; discard work for superseded rooms.
use super::NetworkMenu;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
pub(super) struct Pending {
    key: (u64, u64),
    task: Task<Result<Vec<u8>, String>>,
}
impl NetworkMenu {
    pub(super) fn cache_options(
        &mut self,
        defaults: &nfm_content::RaceOptions,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(lobby) = self.lobby.as_ref().filter(|l| l.is_host()) else {
            self.cache = None;
            return Ok(());
        };
        let Some(view) = lobby.view().filter(|v| !v.members.is_empty()) else {
            return Ok(());
        };
        let key = (view.owner, view.generation);
        if let Some(pending) = &mut self.cache {
            let Some(result) = check_ready(&mut pending.task) else {
                return Ok(());
            };
            let completed = pending.key;
            self.cache = None;
            if key == completed {
                self.lobby
                    .as_mut()
                    .unwrap()
                    .cache_content(result.map_err(std::io::Error::other)?)?;
                self.cached_generation = Some(key);
            }
        }
        if self.cached_generation == Some(key) {
            return Ok(());
        }
        let options = self.options(defaults)?;
        let lobby = self.lobby.as_ref().unwrap();
        let players = lobby.view().unwrap().players()?;
        let cars = lobby.shared_cars();
        self.cache = Some(Pending {
            key,
            task: AsyncComputeTaskPool::get().spawn(async move {
                nfm_content::manifest::Manifest::pack_with_cars(
                    &options,
                    players,
                    options.directory.as_deref(),
                    &cars,
                )
                .and_then(|m| m.encode())
                .map_err(|error| error.to_string())
            }),
        });
        Ok(())
    }
}
