//! Compare the production decoder's amplitude scale with an independent Java mixer fixture.
use super::*;
use bevy::audio::Decodable;

fn constant_module(volume: u8, channels: usize) -> Vec<u8> {
    let mut bytes = vec![0; 1084 + 1024 + 8];
    bytes[42..44].copy_from_slice(&4_u16.to_be_bytes()); // Eight sample bytes.
    bytes[45] = volume;
    bytes[46..48].copy_from_slice(&2_u16.to_be_bytes()); // Loop starts at byte four.
    bytes[48..50].copy_from_slice(&2_u16.to_be_bytes());
    bytes[950] = 1;
    bytes[1080..1084].copy_from_slice(b"M.K.");
    for channel in 0..channels {
        bytes[1084 + channel * 4..1088 + channel * 4].copy_from_slice(&[1, 0xac, 0x10, 0]);
    }
    bytes[1084 + 1024..].fill(64);
    bytes
}

#[test]
fn java_mixer_gain_converts_to_the_rust_decoder_scale() {
    for bytes in bundled::TRACKS.iter().copied().chain([
        bundled::MENU,
        bundled::CARS,
        bundled::STAGES,
        bundled::NFM2_MENU,
        bundled::NFM2_CARS,
        bundled::NFM2_STAGES,
    ]) {
        assert_eq!(
            xmrs::prelude::Module::load_mod(bytes)
                .unwrap()
                .get_num_channels(),
            4,
            "gain conversion assumes the bundled four-channel MOD mixer scale"
        );
    }
    let mut bases = std::collections::BTreeMap::new();
    for volume in [32, 64] {
        for channels in [1, 4] {
            let audio = tracker::render(&constant_module(volume, channels)).unwrap();
            // Skip voice startup/ramping; fold down our stereo output to Java's mono.
            let mut decoder = audio.decoder().skip(4096);
            let mono = f32::midpoint(decoder.next().unwrap(), decoder.next().unwrap());
            bases.insert((volume, channels), mono);
        }
    }
    for row in include_str!("../../tests/fixtures/java_audio_gain.csv")
        .lines()
        .skip(1)
    {
        let fields = row.split(',').collect::<Vec<_>>();
        let effective = fields[2].parse::<f32>().unwrap();
        let volume = fields[3].parse::<u8>().unwrap();
        let channels = fields[4].parse::<u8>().unwrap();
        let expected = fields[5].parse::<f32>().unwrap() / 32768.0;
        let key = format!("{}.mod.toml", fields[0]);
        let source = bundled::SIDECARS
            .iter()
            .find(|(file, _)| *file == key)
            .unwrap()
            .1;
        let gain = nfm_content::audio_metadata::AudioMetadata::parse(source)
            .unwrap()
            .gain;
        assert_eq!(gain, effective / 256.0, "{}", fields[0]);
        let actual = bases[&(volume, usize::from(channels))] * gain;
        // Java maps source volume 64 to 63, then truncates each voice's gain
        // to an integer. Bound those two quantizations rather than tune to them.
        let quantum = 64.0 * f32::from(channels) / 32768.0;
        let bound = quantum * (1.0 + gain) + 2.0 / 32768.0;
        assert!(
            (actual - expected).abs() <= bound,
            "{row}: Rust {actual}, Java {expected}"
        );
    }
}
