//! Lobby cars use the shared roster order, exactly as race startup does.
use super::{
    CarAsset, CarSnapshot, LineupRender, LineupWork, PlayerId, Selection, framing, presentation,
};
use bevy::prelude::*;
use nfm_sim::player::PlayerSelection;

pub(in crate::menu) fn update(
    network: Res<crate::menu::network::NetworkMenu>,
    page: Res<crate::menu::Page>,
    selection: Res<Selection>,
    mut work: LineupWork,
    cars: Res<Assets<CarAsset>>,
    mut commands: Commands,
    mut render: LineupRender,
) {
    if *page == crate::menu::Page::Starting {
        return;
    }
    let (Some(lobby), Some(preloaded), Some(track), Some(scene)) = (
        network.lobby.as_ref(),
        work.preloaded.as_deref(),
        work.track.as_deref(),
        work.scene.as_deref_mut(),
    ) else {
        return;
    };
    let Some(view) = lobby.view().filter(|v| !v.members.is_empty()) else {
        return;
    };
    if scene.selection != *selection {
        return;
    }
    let mut roster: Vec<(u64, PlayerSelection)> = view
        .members
        .iter()
        .map(|member| (member.id, member.selection.clone()))
        .collect();
    // A local paint/model edit is visible immediately, before its round trip.
    if let Some((_, player)) = roster.iter_mut().find(|(id, _)| *id == lobby.local_id()) {
        player.car = Some(render.library.cars[selection.car].key.clone());
        player.paint = selection.paint;
    }
    if scene.roster.as_ref() == Some(&roster) {
        return;
    }
    let definitions = roster
        .iter()
        .map(|(_, player)| {
            let key = player
                .car
                .as_deref()
                .unwrap_or(nfm_sim::catalog::CAR_NAMES[0]);
            let index = render
                .library
                .cars
                .iter()
                .position(|entry| entry.key == key)?;
            cars.get(preloaded.0.get(index)?)
                .map(|asset| asset.0.clone())
        })
        .collect::<Option<Vec<_>>>();
    let Some(definitions) = definitions else {
        return; // Keep the installed lineup while a shared model is loading.
    };
    let players = view.players().expect("validated lobby roster");
    let local = roster
        .iter()
        .position(|(id, _)| *id == lobby.local_id())
        .unwrap_or(0);
    commands.entity(scene.car).despawn();
    for entity in scene.other_cars.drain(..) {
        commands.entity(entity).despawn();
    }
    for (index, ((_, player), definition)) in roster.iter().zip(&definitions).enumerate() {
        let snapshot = CarSnapshot::on_grid(
            track,
            definition,
            PlayerId(u8::try_from(index).expect("bounded lobby roster")),
            players,
        );
        let entity = presentation::spawn_car(
            &mut commands,
            &mut render.meshes,
            (&mut render.materials, &mut render.car_materials),
            &snapshot,
            definition,
            player.paint.unwrap_or_default(),
            &mut render.car_assets,
        );
        commands.entity(entity).insert(ChildOf(scene.root));
        if index == local {
            scene.car = entity;
            scene.framing = framing(track, &snapshot);
        } else {
            scene.other_cars.push(entity);
        }
    }
    scene.roster = Some(roster);
}
