use nfm_content::{
    RaceOptions,
    campaign::{Campaign, Edition, Progress},
    user_data,
};
use nfm_sim::{catalog::CAR_NAMES, roster::PlayerCount};
use std::{collections::BTreeMap, path::Path};
fn example() -> Campaign {
    Campaign::load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/content"),
        "campaigns/weekend/campaign.toml",
    )
    .unwrap()
}
#[test]
fn custom_campaign_uses_the_real_race_and_progress_paths() {
    let campaign = example();
    let mut progress = Progress::default();
    assert!(!campaign.car_available("masheen", 0));
    assert!(!progress.win_campaign(&campaign, 1));
    let race = campaign
        .race(0, CAR_NAMES[0], &RaceOptions::default())
        .unwrap();
    assert_eq!(race.cars.last().unwrap(), "masheen");
    assert_eq!(race.ai.len(), 3);
    assert_eq!(race.ambush_spots, Some(vec![[0, 0, 4000]]));
    let definition = race.load(PlayerCount::new(1).unwrap()).unwrap();
    assert_eq!(definition.track().ambush_spots, [[0, 0, 4000]]);
    assert!(progress.win_campaign(&campaign, 0));
    assert!(!progress.win_campaign(&campaign, 0));
    assert!(campaign.car_available("masheen", progress.completed_campaign(&campaign)));
    let second = campaign
        .race(1, "masheen", &RaceOptions::default())
        .unwrap();
    assert_eq!(second.cars.last().unwrap(), "king");
    assert_eq!(second.ai.len(), 3);
    second.load(PlayerCount::new(1).unwrap()).unwrap();
    progress.win(Edition::Nfm1, 0);
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("progress.toml");
    user_data::save_progress(&path, &progress).unwrap();
    let mut restored = user_data::load_progress(&path).unwrap();
    assert_eq!(restored.completed_campaign(&campaign), 1);
    restored.reset_campaign(&campaign.id);
    assert_eq!(restored.completed_campaign(&campaign), 0);
    assert_eq!(restored.completed(Edition::Nfm1), 1);
}
#[test]
fn original_unlocks_and_bosses_are_retained_as_data() {
    for (edition, bosses, unlocks) in [
        (
            Edition::Nfm1,
            vec![5, 5, 6, 6, 11, 11, 14, 14, 15, 15],
            vec![5, 6, 11, 14, 15],
        ),
        (
            Edition::Nfm2,
            vec![8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13, 14, 14, 15, 15],
            (8..16).collect(),
        ),
    ] {
        for (index, boss) in bosses.into_iter().enumerate() {
            assert_eq!(edition.boss(index), Some(boss));
        }
        assert_eq!(edition.boss(edition.len() - 1), None);
        for (index, car) in unlocks.into_iter().enumerate() {
            assert!(!edition.car_available(car, index * 2 + 1));
            assert!(edition.car_available(car, index * 2 + 2));
        }
    }
}
#[test]
fn malformed_campaigns_fail_with_the_stage_filename() {
    let manifest =
        "id='test'\nname='Test'\nbots=2\nstarting_cars=['2000tornados','nimi']\nstages=['01.toml']";
    for invalid in [
        "track='../secret'",
        "track='1'\nboss='king'\nrivals=['nimi','lescrab']",
        "track='1'\nunknown=true",
        "track='1'\nmusic=0",
        "track='1'\n[ai]\nroles=['unknown']",
        "track='1'\n[[profiles]]\npreset='nonsense'",
        "track='1'\nrivals=['nimi','nimi']",
    ] {
        let files = BTreeMap::from([("campaign.toml", manifest), ("01.toml", invalid)]);
        let error = Campaign::read("campaign.toml", |key| Ok(files[key].to_owned())).unwrap_err();
        assert!(error.contains("01.toml"), "{error}");
    }
    for invalid in [
        manifest.replace("['01.toml']", "['../escape.toml']"),
        manifest.replace("bots=2", "bots=0"),
        manifest.replace("id='test'", "id='../test'"),
    ] {
        assert!(Campaign::read("campaign.toml", |_| Ok(invalid.clone())).is_err());
    }
}

#[test]
fn existing_progress_is_already_the_generic_campaign_map() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("progress.toml");
    std::fs::write(&path, "nfm1 = 3\nnfm2 = 4\nweekend = 1\n").unwrap();
    let progress = user_data::load_progress(&path).unwrap();
    assert_eq!(progress.completed(Edition::Nfm1), 3);
    assert_eq!(progress.completed(Edition::Nfm2), 4);
    assert_eq!(progress.completed_campaign(&example()), 1);
}
