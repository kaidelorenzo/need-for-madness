//! Tracker decoding is CPU-only and independently testable without an audio device.
use bevy::{
    audio::{ChannelCount, Decodable, SampleRate, Source},
    prelude::*,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use xmrs::prelude::Module;
use xmrsplayer::observer::{PlayerObserver, RowContext};
use xmrsplayer::prelude::XmrsPlayer;
const RATE: u32 = 44_100;
const MAX_SAMPLES: usize = 44_100 * 2 * 600;
#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("invalid music file: {0}")]
    Module(String),
    #[error("soundtrack is empty or exceeds ten minutes / 128 MiB decoded PCM")]
    Duration,
}
#[derive(Asset, TypePath)]
pub(super) struct TrackerAudio {
    pub title: Option<String>,
    pub gain: f32,
    samples: Arc<[i16]>,
    channels: ChannelCount,
    sample_rate: SampleRate,
}
pub(super) fn render(bytes: &[u8]) -> Result<TrackerAudio, Error> {
    let module = Module::load_mod(bytes).map_err(|e| Error::Module(e.to_string()))?;
    let mut player = XmrsPlayer::new(&module, RATE, 0);
    // xmrsplayer's per-coordinate loop limit treats MOD pattern-delay repeats
    // as song restarts (stage 4 stops on its delayed row 27). The importer's
    // resolved timeline already includes these intentional rows. Observe one
    // complete timeline pass, leaving tracker timing and playback to the library.
    let rows = module
        .timeline_map
        .entries
        .iter()
        .filter(|row| row.song == 0)
        .count();
    if rows == 0 {
        return Err(Error::Duration);
    }
    let ended = Arc::new(AtomicBool::new(false));
    player.add_observer(Box::new(SongPass {
        remaining: rows,
        ended: ended.clone(),
    }));
    let mut samples = Vec::new();
    while let Some((left, right)) = player.sample(true) {
        if ended.load(Ordering::Relaxed) {
            break;
        }
        samples.extend([left, right]);
        if samples.len() > MAX_SAMPLES {
            return Err(Error::Duration);
        }
    }
    if samples.is_empty() || samples.len() > MAX_SAMPLES || !samples.len().is_multiple_of(2) {
        return Err(Error::Duration);
    }
    Ok(TrackerAudio {
        gain: 1.0,
        title: Some(module.name.trim_matches(char::from(0)).trim().to_owned())
            .filter(|title| !title.is_empty()),
        samples: samples.into(),
        channels: ChannelCount::new(2).expect("stereo"),
        sample_rate: SampleRate::new(RATE).expect("positive sample rate"),
    })
}

struct SongPass {
    remaining: usize,
    ended: Arc<AtomicBool>,
}
impl PlayerObserver for SongPass {
    fn on_row(&mut self, _row: &RowContext<'_>) {
        if self.remaining == 0 {
            self.ended.store(true, Ordering::Relaxed);
        } else {
            self.remaining -= 1;
        }
    }
}
/// Decode recordings at their native rate; the audio mixer handles playback resampling.
/// Quantization clamps decoder samples to i16; the mixer converts back to f32.
#[allow(clippy::cast_possible_truncation)]
pub(super) fn decode(bytes: Vec<u8>, is_mod: bool) -> Result<TrackerAudio, Error> {
    if is_mod {
        return render(&bytes);
    }
    let decoder = rodio::Decoder::try_from(std::io::Cursor::new(bytes))
        .map_err(|error| Error::Module(error.to_string()))?;
    if decoder
        .total_duration()
        .is_some_and(|duration| duration > Duration::from_secs(600))
    {
        return Err(Error::Duration);
    }
    let channels = decoder.channels();
    let sample_rate = decoder.sample_rate();
    let duration_samples = u64::from(sample_rate.get()) * u64::from(channels.get()) * 600;
    let limit =
        usize::try_from(duration_samples.min(64 * 1024 * 1024)).expect("bounded PCM samples");
    // Iterate the decoder directly: codecs may report an empty initial span
    // while their first packet only primes the decoder (notably Ogg Vorbis).
    let samples: Vec<_> = decoder
        .take(limit + 1)
        .map(|sample| (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)
        .collect();
    if samples.is_empty()
        || samples.len() > limit
        || !samples.len().is_multiple_of(usize::from(channels.get()))
    {
        return Err(Error::Duration);
    }
    Ok(TrackerAudio {
        gain: 1.0,
        title: None,
        samples: samples.into(),
        channels,
        sample_rate,
    })
}
impl Decodable for TrackerAudio {
    type Decoder = LoopingPcm;
    fn decoder(&self) -> LoopingPcm {
        LoopingPcm {
            samples: self.samples.clone(),
            cursor: 0,
            channels: self.channels,
            sample_rate: self.sample_rate,
        }
    }
}
/// One shared PCM allocation, with no per-loop buffering or allocations on the audio thread.
pub(super) struct LoopingPcm {
    samples: Arc<[i16]>,
    cursor: usize,
    channels: ChannelCount,
    sample_rate: SampleRate,
}
impl Iterator for LoopingPcm {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let sample = self.samples[self.cursor];
        self.cursor = (self.cursor + 1) % self.samples.len();
        Some(f32::from(sample) / 32768.0)
    }
}
impl Source for LoopingPcm {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_recordings_decode_at_native_rate_and_loop() {
        // The Ogg/MP3 fixtures are 0.1 seconds of mono 440 Hz at 22,050 Hz.
        for bytes in [
            include_bytes!("../../../../assets/sounds/powerup.wav").as_slice(),
            include_bytes!("../../tests/fixtures/music/tone.ogg").as_slice(),
            include_bytes!("../../tests/fixtures/music/tone.mp3").as_slice(),
        ] {
            let audio = decode(bytes.to_vec(), false).unwrap();
            assert!(!audio.samples.is_empty());
            assert!(audio.samples.iter().any(|sample| *sample != 0));
            let source = audio.decoder();
            assert_eq!(source.channels().get(), 1);
            assert_eq!(source.sample_rate().get(), 22050);
            assert!(source.total_duration().is_none());
        }
        assert!(decode(b"invalid audio".to_vec(), false).is_err());
    }

    #[test]
    fn every_original_module_renders_audible_samples() {
        for (index, bytes) in super::super::bundled::TRACKS.iter().enumerate() {
            let audio = render(bytes).unwrap();
            let samples = &audio.samples;
            assert!(samples.len() > RATE as usize * 4, "stage {}", index + 1);
            assert!(
                samples.iter().any(|&sample| sample.abs_diff(0) > 32),
                "stage {} is silent",
                index + 1
            );
        }
    }
    #[test]
    fn stage_four_renders_the_song_beyond_its_opening_pattern() {
        let bytes = super::super::bundled::TRACKS[3];
        let audio = render(bytes).unwrap();
        assert!(
            audio.samples.len() > RATE as usize * 2 * 60,
            "stage 4 was truncated to an opening fragment"
        );
    }

    #[test]
    fn a_complete_song_loops_without_copying_or_restarting_on_simulation_ticks() {
        let audio = render(super::super::bundled::TRACKS[0]).unwrap();
        assert!(audio.samples.len() > RATE as usize * 2);
        let mut source = audio.decoder();
        let first: Vec<_> = source.by_ref().take(100).collect();
        source.cursor = 0;
        assert_eq!(source.by_ref().take(100).collect::<Vec<_>>(), first);
        source.cursor = audio.samples.len() - 1;
        assert_eq!(
            source.next(),
            Some(f32::from(*audio.samples.last().unwrap()) / 32768.0)
        );
        assert_eq!(source.next(), Some(f32::from(audio.samples[0]) / 32768.0));
        assert!(Arc::ptr_eq(&source.samples, &audio.samples));
        assert!(render(b"not a module").is_err());
    }
    #[test]
    fn original_menu_modules_render_audible_pcm_after_their_intros() {
        for bytes in [
            super::super::bundled::MENU,
            super::super::bundled::CARS,
            super::super::bundled::STAGES,
            super::super::bundled::NFM2_MENU,
            super::super::bundled::NFM2_CARS,
            super::super::bundled::NFM2_STAGES,
        ] {
            let audio = render(bytes).unwrap();
            let first = audio
                .samples
                .iter()
                .position(|sample| sample.abs_diff(0) > 32)
                .expect("menu theme must contain audible samples");
            // The source theme opens with a silent pattern (~6.4 seconds).
            assert!(first < RATE as usize * 2 * 8);
        }
    }
}
