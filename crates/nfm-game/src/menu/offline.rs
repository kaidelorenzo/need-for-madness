//! Build the single-player lineup without blocking the preview and camera.
use super::{
    LaunchPlan, Page, Selection, campaign::Campaigns, library::Library, network, opponents::Pool,
};
use crate::{
    content::{CarAsset, StageAsset},
    race::{RacePhase, startup::OfflinePreload},
};
use bevy::{
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use nfm_content::RaceOptions;
use nfm_sim::{player::PlayerSelection, roster::PlayerCount};

pub(super) struct Request {
    pub choice: network::Choice,
    pub selection: Selection,
    pub defaults: RaceOptions,
    pub library: Library,
    pub campaigns: Campaigns,
    pub pool: Pool,
    pub player: PlayerSelection,
}

#[derive(Resource)]
pub(super) struct Preparing(Task<Result<LaunchPlan, String>>);

impl Preparing {
    #[cfg(test)]
    pub(super) fn controlled() -> (
        Self,
        futures::channel::oneshot::Sender<Result<LaunchPlan, String>>,
    ) {
        let (sender, receiver) = futures::channel::oneshot::channel();
        let task = AsyncComputeTaskPool::get().spawn(async move {
            receiver
                .await
                .unwrap_or_else(|_| Err("preparation cancelled".into()))
        });
        (Self(task), sender)
    }
    pub(super) fn start(request: Request) -> Self {
        let started = std::time::Instant::now();
        debug!("Preparing offline race lineup");
        Self(AsyncComputeTaskPool::get().spawn(async move {
            let Request {
                choice,
                selection,
                defaults,
                library,
                campaigns,
                pool,
                player,
            } = request;
            let options = if choice == network::Choice::Freeplay && campaigns.preset.is_none() {
                pool.options(selection, &defaults, &library)
                    .map_err(|error| error.to_string())?
            } else {
                campaigns
                    .options(choice, &selection, &defaults, &library)
                    .map_err(|error| error.to_string())?
            };
            let options = options
                .with_players(&[library.player(selection, &player)])
                .map_err(|error| error.to_string())?;
            debug!(
                stage = %options.stage,
                elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
                "Offline race lineup ready"
            );
            Ok(LaunchPlan(
                options,
                PlayerCount::new(1).map_err(|error| error.to_string())?,
                0,
            ))
        }))
    }
}

pub(super) fn poll(
    mut commands: Commands,
    pending: Option<ResMut<Preparing>>,
    mut page: ResMut<Page>,
    mut network: ResMut<network::NetworkMenu>,
) {
    let Some(mut pending) = pending else {
        return;
    };
    let Some(result) = check_ready(&mut pending.0) else {
        return;
    };
    commands.remove_resource::<Preparing>();
    match result {
        Ok(plan) if *page == Page::Starting => {
            commands.insert_resource(plan);
        }
        Err(error) if *page == Page::Starting => {
            network.error = Some(error);
            *page = Page::Cars;
            commands.remove_resource::<crate::audio::MenuMusic>();
            commands.remove_resource::<crate::audio::StageSong>();
        }
        Ok(_) | Err(_) => {}
    }
}

pub(super) fn preload_race(
    mut commands: Commands,
    (page, next): (Res<Page>, Res<NextState<RacePhase>>),
    plan: Option<Res<LaunchPlan>>,
    network: Res<network::NetworkMenu>,
    server: Res<AssetServer>,
    (stages, cars): (Res<Assets<StageAsset>>, Res<Assets<CarAsset>>),
    preload: Option<ResMut<OfflinePreload>>,
) {
    // Launch consumes the lobby agreement in this same menu update. Keep the
    // existing local job for handoff without starting a new job at that point.
    if matches!(*next, NextState::Pending(RacePhase::Preparing)) {
        return;
    }
    if let Some(plan) = plan.filter(|_| *page == Page::Starting && network.launch.is_none()) {
        if let Some(mut preload) = preload {
            preload.poll(&server, &stages, &cars);
        } else {
            commands.insert_resource(OfflinePreload::request(&server, plan.0.clone(), plan.1));
        }
    } else if preload.is_some() {
        commands.remove_resource::<OfflinePreload>();
    }
}
