//! Bevy's `AudioPlugin` owns a private, single-use device. Keep Bevy's playback
//! components but attach our two source types to a replaceable Rodio mixer.
use super::{effect_asset::EffectAudio, tracker::TrackerAudio};
use bevy::{
    audio::{AudioSinkPlayback, PlaybackMode, SpatialAudioSink},
    prelude::*,
};
use rodio::{Player, Source, SpatialPlayer, mixer::Mixer};
mod device;
#[cfg(test)]
mod tests;

pub(crate) struct OutputPlugin;

#[derive(Resource, Default)]
struct Output(Option<Mixer>);

impl Plugin for OutputPlugin {
    fn build(&self, app: &mut App) {
        let (tx, rx) = async_channel::bounded(1);
        if let Err(error) = std::thread::Builder::new()
            .name("audio-output".into())
            .spawn(move || device::monitor(&tx))
        {
            warn!(%error, "Audio output unavailable");
        }
        app.init_resource::<Output>()
            .add_systems(First, move |mut output: ResMut<Output>| {
                if let Ok(mixer) = rx.try_recv() {
                    output.0 = mixer;
                }
            })
            .add_systems(
                PostUpdate,
                (music, effects).after(TransformSystems::Propagate),
            );
    }
}

fn configure<T: AudioSinkPlayback>(mut sink: T, settings: &PlaybackSettings) -> T {
    sink.set_volume(settings.volume);
    if settings.muted {
        sink.mute();
    }
    if settings.paused {
        sink.pause();
    } else {
        sink.play();
    }
    sink
}

fn music(
    mut commands: Commands,
    output: Res<Output>,
    assets: Res<Assets<TrackerAudio>>,
    mut tracks: Query<(
        Entity,
        &AudioPlayer<TrackerAudio>,
        &mut PlaybackSettings,
        Option<&AudioSink>,
    )>,
) {
    for (entity, track, mut settings, sink) in &mut tracks {
        if let Some(sink) = sink {
            if !output.is_changed() {
                continue;
            }
            settings.start_position =
                Some(settings.start_position.unwrap_or_default() + sink.position());
            commands.entity(entity).remove::<AudioSink>();
        }
        let (Some(mixer), Some(audio)) = (&output.0, assets.get(&track.0)) else {
            continue;
        };
        let player = Player::connect_new(mixer);
        player.pause();
        player.append(
            audio
                .decoder()
                .resume(settings.start_position.unwrap_or_default()),
        );
        commands
            .entity(entity)
            .insert(configure(AudioSink::new(player), &settings));
    }
}

type Voices<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static AudioPlayer<EffectAudio>,
        &'static PlaybackSettings,
        Option<&'static GlobalTransform>,
        Option<&'static AudioSink>,
        Option<&'static SpatialAudioSink>,
    ),
>;

fn effects(
    mut commands: Commands,
    output: Res<Output>,
    assets: Res<Assets<EffectAudio>>,
    listener: Query<(&SpatialListener, &GlobalTransform)>,
    voices: Voices,
) {
    let (left, right) =
        listener
            .iter()
            .next()
            .map_or((Vec3::ZERO, Vec3::ZERO), |(ears, transform)| {
                (
                    transform.transform_point(ears.left_ear_offset),
                    transform.transform_point(ears.right_ear_offset),
                )
            });
    for (entity, handle, settings, transform, regular, spatial) in &voices {
        let looping = matches!(settings.mode, PlaybackMode::Loop);
        let attached = regular.is_some() || spatial.is_some();
        if !looping
            && (output.0.is_none()
                || (attached && output.is_changed())
                || regular.is_some_and(AudioSink::empty)
                || spatial.is_some_and(SpatialAudioSink::empty))
        {
            // Never replay a collision or countdown from before the outage.
            commands.entity(entity).despawn();
            continue;
        }
        let scale = settings.spatial_scale.unwrap_or_default().0;
        let emitter = transform.map_or(Vec3::ZERO, GlobalTransform::translation) * scale;
        if attached && !output.is_changed() {
            if let Some(sink) = spatial {
                sink.set_ears_position(left * scale, right * scale);
                sink.set_emitter_position(emitter);
            }
            continue;
        }
        if attached {
            commands
                .entity(entity)
                .remove::<(AudioSink, SpatialAudioSink)>();
        }
        let (Some(mixer), Some(audio)) = (&output.0, assets.get(&handle.0)) else {
            continue;
        };
        let source = audio.decoder();
        if settings.spatial {
            let player = SpatialPlayer::connect_new(
                mixer,
                emitter.into(),
                (left * scale).into(),
                (right * scale).into(),
            );
            player.pause();
            if looping {
                player.append(source.repeat_infinite());
            } else {
                player.append(source);
            }
            commands
                .entity(entity)
                .insert(configure(SpatialAudioSink::new(player), settings));
        } else {
            let player = Player::connect_new(mixer);
            player.pause();
            if looping {
                player.append(source.repeat_infinite());
            } else {
                player.append(source);
            }
            commands
                .entity(entity)
                .insert(configure(AudioSink::new(player), settings));
        }
    }
}
