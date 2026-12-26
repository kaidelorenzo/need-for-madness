use super::*;
use crate::audio::tracker;
use rodio::mixer::{MixerSource, mixer};

fn replace_device(app: &mut App) -> MixerSource {
    let (mixer, samples) = mixer(2.try_into().unwrap(), 44_100.try_into().unwrap());
    app.insert_resource(Output(Some(mixer)));
    app.update();
    samples
}

#[test]
fn music_resumes_after_an_outage_and_a_second_device_change() {
    let mut app = App::new();
    app.init_resource::<Output>()
        .init_resource::<Assets<TrackerAudio>>()
        .add_systems(PostUpdate, music);
    let audio = tracker::decode(
        include_bytes!("../../../tests/fixtures/music/tone.ogg").to_vec(),
        false,
    )
    .unwrap();
    let track = app
        .world_mut()
        .resource_mut::<Assets<TrackerAudio>>()
        .add(audio);
    let entity = app
        .world_mut()
        .spawn((AudioPlayer(track), PlaybackSettings::ONCE))
        .id();
    app.update();
    assert!(app.world().get::<AudioSink>(entity).is_none());

    let mut samples = replace_device(&mut app);
    assert!(
        samples
            .by_ref()
            .take(4096)
            .any(|sample| sample.abs() > 0.001)
    );
    samples.by_ref().take(12000).for_each(drop);
    let position = app.world().get::<AudioSink>(entity).unwrap().position();
    assert!(!position.is_zero());
    drop(samples);
    app.insert_resource(Output(None));
    app.update();
    assert!(app.world().get::<AudioSink>(entity).is_none());
    let mut settings = app.world_mut().get_mut::<PlaybackSettings>(entity).unwrap();
    assert_eq!(settings.start_position, Some(position));
    settings.paused = true;
    settings.muted = true;
    settings.volume = bevy::audio::Volume::Linear(0.3);
    for _ in 0..2 {
        let samples = replace_device(&mut app);
        let sink = app.world().get::<AudioSink>(entity).unwrap();
        assert!(sink.is_paused() && sink.is_muted());
        assert_eq!(sink.volume(), bevy::audio::Volume::Linear(0.3));
        assert!(samples.take(4096).all(|sample| sample == 0.0));
        assert_eq!(
            app.world()
                .get::<PlaybackSettings>(entity)
                .unwrap()
                .start_position,
            Some(position)
        );
    }
}

#[test]
fn reconnect_rebuilds_spatial_and_local_loops_and_discards_stale_cues() {
    use crate::audio::{EffectsSourcesPlugin, effect_asset::EffectLoader};
    use std::time::{Duration, Instant};
    let mut app = App::new();
    app.add_plugins((
        EffectsSourcesPlugin,
        MinimalPlugins,
        bevy::asset::AssetPlugin::default(),
    ))
    .init_asset::<EffectAudio>()
    .init_asset_loader::<EffectLoader>()
    .init_resource::<Output>()
    .add_systems(PostUpdate, effects);
    app.finish();
    app.cleanup();
    let handle: Handle<EffectAudio> = app
        .world()
        .resource::<AssetServer>()
        .load("effects://00.wav");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !app
        .world()
        .resource::<Assets<EffectAudio>>()
        .contains(&handle)
    {
        app.update();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    app.world_mut().spawn(SpatialListener::new(0.4));
    let engine = app
        .world_mut()
        .spawn((AudioPlayer(handle.clone()), PlaybackSettings::LOOP))
        .id();
    let other = app
        .world_mut()
        .spawn((
            AudioPlayer(handle.clone()),
            PlaybackSettings::LOOP.with_spatial(true),
            GlobalTransform::from_translation(Vec3::X),
        ))
        .id();
    let mut first = replace_device(&mut app);
    assert!(first.by_ref().take(8192).any(|sample| sample.abs() > 0.001));
    let impact = app
        .world_mut()
        .spawn((AudioPlayer(handle.clone()), PlaybackSettings::DESPAWN))
        .id();
    app.update();
    assert!(app.world().get::<AudioSink>(impact).is_some());
    drop(first);
    app.insert_resource(Output(None));
    app.update();
    assert!(app.world().get_entity(impact).is_err());
    assert!(app.world().get::<AudioSink>(engine).is_none());
    assert!(app.world().get::<SpatialAudioSink>(other).is_none());
    let missed = app
        .world_mut()
        .spawn((AudioPlayer(handle.clone()), PlaybackSettings::DESPAWN))
        .id();
    app.update();
    assert!(app.world().get_entity(missed).is_err());
    let mut second = replace_device(&mut app);
    assert!(app.world().get::<AudioSink>(engine).is_some());
    assert!(app.world().get::<SpatialAudioSink>(other).is_some());
    assert!(
        second
            .by_ref()
            .take(8192)
            .any(|sample| sample.abs() > 0.001)
    );
    let fresh = app
        .world_mut()
        .spawn((AudioPlayer(handle), PlaybackSettings::DESPAWN))
        .id();
    app.update();
    second.take(441_000).for_each(drop);
    app.update();
    assert!(app.world().get_entity(fresh).is_err());
}
