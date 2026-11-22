//! Package succession assets off the UI thread; discard work for superseded rooms.
use super::NetworkMenu;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
pub(super) struct Pending {
    pub(super) view: nfm_net::lobby::View,
    pub(super) task: Task<Result<nfm_net::SharedContent, String>>,
}
pub(super) fn build(
    view: nfm_net::lobby::View,
    host_options: Option<nfm_content::RaceOptions>,
    content_root: Option<std::path::PathBuf>,
    defaults: nfm_content::RaceOptions,
    cars: std::collections::BTreeMap<String, String>,
) -> Task<Result<nfm_net::SharedContent, String>> {
    AsyncComputeTaskPool::get().spawn(async move {
        let players = view.players().map_err(|error| error.to_string())?;
        let options = NetworkMenu::options_for_view(
            &view,
            host_options.as_ref(),
            content_root.as_ref(),
            &defaults,
        )
        .map_err(|error| error.to_string())?;
        nfm_content::manifest::Manifest::pack_with_cars(
            &options,
            players,
            options.directory.as_deref(),
            &cars,
        )
        .and_then(|manifest| manifest.encode())
        .map(nfm_net::SharedContent::from)
        .map_err(|error| error.to_string())
    })
}
impl NetworkMenu {
    pub(super) fn cache_options(
        &mut self,
        defaults: &nfm_content::RaceOptions,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if self.operation.is_some() || self.received.is_some() {
            return Ok(());
        }
        let Some(lobby) = self.lobby.as_ref().filter(|l| l.is_host()) else {
            self.cache = None;
            return Ok(());
        };
        let Some(view) = lobby.view().filter(|v| !v.members.is_empty()).cloned() else {
            return Ok(());
        };
        if self
            .cache
            .as_ref()
            .is_some_and(|pending| pending.view != view)
        {
            self.cache = None;
        }
        if let Some(pending) = &mut self.cache {
            let Some(result) = check_ready(&mut pending.task) else {
                return Ok(());
            };
            let completed = pending.view.clone();
            self.cache = None;
            if view == completed {
                let bytes = result.map_err(std::io::Error::other)?;
                self.lobby.as_mut().unwrap().cache_content(bytes.clone())?;
                self.cached_view = Some(completed);
                self.cached_manifest = Some(bytes);
            }
        }
        if self.cached_view.as_ref() == Some(&view) {
            return Ok(());
        }
        let lobby = self.lobby.as_ref().unwrap();
        let cars = lobby.shared_cars();
        let host_options = self.host_options.clone();
        let content_root = self.content_root.clone();
        let defaults = defaults.clone();
        self.cache = Some(Pending {
            view: view.clone(),
            task: build(view, host_options, content_root, defaults, cars),
        });
        Ok(())
    }
}
