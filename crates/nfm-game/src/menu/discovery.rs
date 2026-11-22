//! Load the user content index and campaign progress without blocking the UI.
use super::{Defaults, Selection, browse::Browser, campaign::Campaigns, library::Library};
use bevy::{
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};

#[derive(Resource, Default)]
pub(super) struct Discovery {
    task: Option<Task<(Library, Campaigns)>>,
    pub(super) ready: bool,
    pub(super) local: Option<Library>,
}

/// Selection inputs retained across an early return to the menu, before the
/// custom library has been indexed. Built-in indices alone cannot identify a
/// custom stage or car.
#[derive(Resource)]
pub(super) struct DeferredSelection {
    pub(super) stage: String,
    pub(super) car: Option<String>,
    pub(super) restore_browser: bool,
}

pub(super) fn start(
    defaults: Res<Defaults>,
    library: Res<Library>,
    mut discovery: ResMut<Discovery>,
) {
    if discovery.ready || discovery.task.is_some() {
        return;
    }
    let explicit_root = defaults.assets.is_some();
    let mut library = (*library).clone();
    discovery.task = Some(AsyncComputeTaskPool::get().spawn(async move {
        library.finish_index(explicit_root);
        let mut campaigns = Campaigns::default();
        campaigns.discover(&mut library);
        (library, campaigns)
    }));
}

pub(super) fn poll(
    mut commands: Commands,
    mut discovery: ResMut<Discovery>,
    mut library: ResMut<Library>,
    mut campaigns: ResMut<Campaigns>,
    mut browser: ResMut<Browser>,
    selection: Option<ResMut<Selection>>,
    deferred: Option<Res<DeferredSelection>>,
) {
    let Some(task) = discovery.task.as_mut() else {
        return;
    };
    let Some((loaded_library, loaded_campaigns)) = check_ready(task) else {
        return;
    };
    discovery.local = Some(loaded_library.clone());
    *library = loaded_library;
    *campaigns = loaded_campaigns;
    discovery.task = None;
    discovery.ready = true;
    if deferred.is_some() {
        commands.remove_resource::<DeferredSelection>();
    }
    if let (Some(mut selection), Some(deferred)) = (selection, deferred) {
        selection.stage = library
            .stages
            .iter()
            .position(|entry| entry.key == deferred.stage)
            .unwrap_or(0);
        selection.car = deferred
            .car
            .as_deref()
            .and_then(|key| library.local_car_index(key))
            .unwrap_or(0);
        if deferred.restore_browser {
            browser.restore(&mut selection, &library);
        }
    }
}
