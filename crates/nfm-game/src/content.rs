//! Bevy I/O adapter. Parsed simulation definitions remain independent of Bevy assets.
use bevy::{
    asset::{
        AssetLoader, AssetPath, LoadContext,
        io::{
            AssetSourceBuilder, Reader,
            file::FileAssetReader,
            memory::{Dir, MemoryAssetReader},
        },
    },
    prelude::*,
};
use nfm_content::RaceOptions;
use nfm_sim::{
    car::{BUILTIN_SPECS, CarDefinition},
    catalog::{CAR_NAMES, OBJECT_NAMES},
    model::{Model, ModelError},
    race::Track,
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

// Original CarDefine.names, in the built-in model slot order.
pub(crate) const CAR_LABELS: [&str; 16] = [
    "Tornado Shark",
    "Formula 7",
    "Wow Caninaro",
    "La Vita Crab",
    "Nimi",
    "MAX Revenge",
    "Lead Oxide",
    "Kool Kat",
    "Drifter X",
    "Sword of Justice",
    "High Rider",
    "EL KING",
    "Mighty Eight",
    "M A S H E E N",
    "Radical One",
    "DR Monstaa",
];
/// Original display names, with a readable stem for custom model paths.
pub(crate) fn car_label(key: &str) -> &str {
    CAR_NAMES.iter().position(|&name| name == key).map_or_else(
        || {
            Path::new(key)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or(key)
        },
        |index| CAR_LABELS[index],
    )
}

#[derive(Asset, TypePath)]
pub(super) struct CarAsset(pub Arc<CarDefinition>);
#[derive(Asset, TypePath)]
pub(super) struct ObjectAsset {
    // Own the immutable model for the lifetime of the labeled subasset.
    pub model: Arc<Model>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StageMusic {
    Bundled(u8),
    File(AssetPath<'static>),
}
#[derive(Asset, TypePath)]
pub(super) struct StageAsset {
    pub music: StageMusic,
    pub track: Track,
    /// A reload can replace this asset while keeping the same handle.
    pub revision: Arc<()>,
    #[dependency]
    pub objects: Vec<Handle<ObjectAsset>>,
}
#[derive(Debug, thiserror::Error)]
pub(super) enum LoadError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("content is not UTF-8: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),
    #[error(transparent)]
    Model(#[from] ModelError),
    #[error(transparent)]
    Dependency(#[from] bevy::asset::ReadAssetBytesError),
}
#[derive(Default, TypePath)]
struct CarLoader;
impl AssetLoader for CarLoader {
    type Asset = CarAsset;
    type Settings = ();
    type Error = LoadError;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        (): &(),
        context: &mut LoadContext<'_>,
    ) -> Result<CarAsset, LoadError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let source = String::from_utf8(bytes)?;
        let path = context.path();
        let builtin = (["nfm", "received-builtins"]
            .iter()
            .any(|source| path.source() == &bevy::asset::io::AssetSourceId::from(*source)))
        .then(|| path.path().file_stem().and_then(|name| name.to_str()))
        .flatten()
        .and_then(|name| CAR_NAMES.iter().position(|&car| car == name));
        let car = if let Some(index) = builtin {
            CarDefinition::from_rad(&source, BUILTIN_SPECS[index])?
        } else {
            CarDefinition::custom(&source)?
        };
        Ok(CarAsset(Arc::new(car)))
    }
    fn extensions(&self) -> &[&str] {
        &["rad"]
    }
}
#[derive(Default, TypePath)]
struct StageLoader;
impl AssetLoader for StageLoader {
    type Asset = StageAsset;
    type Settings = ();
    type Error = LoadError;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        (): &(),
        context: &mut LoadContext<'_>,
    ) -> Result<StageAsset, LoadError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let source = String::from_utf8(bytes)?;
        let metadata_path =
            bevy::asset::AssetPath::from_path_buf(context.path().path().with_extension("toml"))
                .with_source(context.path().source().clone_owned());
        let metadata = context.read_asset_bytes(metadata_path).await?;
        let metadata =
            nfm_content::stage_metadata::StageMetadata::parse(&String::from_utf8(metadata)?)
                .map_err(std::io::Error::other)?;
        let music = match metadata.music {
            nfm_content::stage_metadata::Music::Bundled(song) => StageMusic::Bundled(song),
            nfm_content::stage_metadata::Music::File(key) => {
                let path = if context.path().source()
                    == &bevy::asset::io::AssetSourceId::from("received")
                {
                    let namespace = context
                        .path()
                        .path()
                        .components()
                        .next()
                        .ok_or_else(|| std::io::Error::other("missing content namespace"))?
                        .as_os_str();
                    PathBuf::from(namespace).join(&key)
                } else {
                    PathBuf::from(&key)
                };
                let source =
                    if context.path().source() == &bevy::asset::io::AssetSourceId::from("nfm") {
                        bevy::asset::io::AssetSourceId::from("custom")
                    } else {
                        context.path().source().clone_owned()
                    };
                let path = AssetPath::from_path_buf(path).with_source(source);
                let bytes = context.read_asset_bytes(path.clone()).await?;
                nfm_content::stage_metadata::validate_audio(&key, &bytes)
                    .map_err(std::io::Error::other)?;
                StageMusic::File(path)
            }
        };
        let mut models = BTreeMap::new();
        let mut objects = Vec::new();
        for id in nfm_sim::stage::object_ids(&source)? {
            let name = id
                .checked_sub(10)
                .and_then(|id| OBJECT_NAMES.get(id))
                .ok_or(ModelError {
                    line: 0,
                    message: "stage object ID outside 10..77",
                })?;
            let dependency =
                if context.path().source() == &bevy::asset::io::AssetSourceId::from("received") {
                    let namespace = context
                        .path()
                        .path()
                        .components()
                        .next()
                        .ok_or_else(|| std::io::Error::other("missing content namespace"))?
                        .as_os_str()
                        .to_string_lossy();
                    format!("received://{namespace}/models/{name}.rad")
                } else {
                    format!("nfm://models/{name}.rad")
                };
            let bytes = context.read_asset_bytes(dependency).await?;
            let model = Arc::new(Model::parse_object(&String::from_utf8(bytes)?)?);
            let object = ObjectAsset { model };
            models.insert(id, object.model.clone());
            objects.push(context.add_labeled_asset(format!("object-{id}"), object));
        }
        let mut track = Track::parse_stage(&source, |id| {
            models.get(&id).cloned().ok_or(ModelError {
                line: 0,
                message: "stage dependency was not loaded",
            })
        })?;
        metadata.ai.apply_locations(&mut track);
        Ok(StageAsset {
            music,
            track,
            revision: Arc::new(()),
            objects,
        })
    }
    fn extensions(&self) -> &[&str] {
        &["txt"]
    }
}

/// Register sources before `AssetPlugin` is built, including files outside its default root.
/// Each explicitly selected file gets a reader rooted at its parent directory.
pub(super) struct ContentSourcesPlugin {
    directory: Option<PathBuf>,
    files: Vec<(String, PathBuf)>,
    paths: SelectionPaths,
}
#[derive(Clone, Resource)]
pub(super) struct SelectionPaths {
    pub stage: Option<AssetPath<'static>>,
    pub cars: Vec<AssetPath<'static>>,
}
impl SelectionPaths {
    /// Settings have already been validated by the content manifest boundary.
    pub fn from_manifest(options: &RaceOptions) -> Self {
        if let Some(namespace) = options.directory.as_ref().and_then(|directory| {
            directory
                .strip_prefix(nfm_content::user_data::cache_dir().ok()?)
                .ok()
                .map(Path::to_owned)
        }) {
            let path = |key: &str, builtin| {
                AssetPath::from_path_buf(namespace.join(key)).with_source(if builtin {
                    "received-builtins"
                } else {
                    "received"
                })
            };
            return Self {
                stage: if options.stage == "practice" {
                    None
                } else {
                    Some(path(
                        &if options.stage.parse::<u8>().is_ok() {
                            format!("stages/{}.txt", options.stage)
                        } else {
                            options.stage.clone()
                        },
                        false,
                    ))
                },
                cars: options
                    .cars
                    .iter()
                    .map(|key| {
                        if CAR_NAMES.contains(&key.as_str()) {
                            path(&format!("models/{key}.rad"), true)
                        } else {
                            path(key, false)
                        }
                    })
                    .collect(),
            };
        }
        let shared = |key: &str| AssetPath::from_path_buf(PathBuf::from(key)).with_source("custom");
        let stage = if options.stage == "practice" {
            None
        } else if options.stage.parse::<u8>().is_ok() {
            Some(format!("nfm://stages/{}.txt", options.stage).into())
        } else {
            Some(shared(&options.stage))
        };
        let cars = options
            .cars
            .iter()
            .map(|name| {
                if CAR_NAMES.contains(&name.as_str()) {
                    format!("nfm://models/{name}.rad").into()
                } else {
                    shared(name)
                }
            })
            .collect();
        Self { stage, cars }
    }
}
impl ContentSourcesPlugin {
    pub fn for_launch(
        launch: &nfm_config::LaunchMode,
        assets: Option<PathBuf>,
    ) -> std::io::Result<Self> {
        if let Some(selection) = launch.selection() {
            let mut options = selection.clone();
            options.directory = assets;
            Self::new(&options)
        } else {
            Ok(Self {
                directory: assets.as_ref().map(std::path::absolute).transpose()?,
                files: Vec::new(),
                paths: SelectionPaths {
                    stage: None,
                    cars: Vec::new(),
                },
            })
        }
    }
    pub fn new(options: &RaceOptions) -> std::io::Result<Self> {
        let mut files = Vec::new();
        let stage = if options.stage == "practice" {
            None
        } else if options.stage.parse::<u8>().is_ok() {
            Some(format!("nfm://stages/{}.txt", options.stage).into())
        } else {
            Some(file_path(
                selected_file(options, &options.stage),
                "selected-stage",
                &mut files,
            )?)
        };
        let cars = options
            .cars
            .iter()
            .enumerate()
            .map(|(index, name)| {
                if CAR_NAMES.contains(&name.as_str()) {
                    Ok(format!("nfm://models/{name}.rad").into())
                } else {
                    file_path(
                        selected_file(options, name),
                        &format!("selected-car-{index}"),
                        &mut files,
                    )
                }
            })
            .collect::<std::io::Result<_>>()?;
        Ok(Self {
            directory: options
                .directory
                .as_ref()
                .map(std::path::absolute)
                .transpose()?,
            files,
            paths: SelectionPaths { stage, cars },
        })
    }
}
fn selected_file(options: &RaceOptions, name: &str) -> PathBuf {
    options
        .directory
        .as_ref()
        .map_or_else(|| PathBuf::from(name), |root| root.join(name))
}
fn file_path(
    name: impl AsRef<Path>,
    source: &str,
    files: &mut Vec<(String, PathBuf)>,
) -> std::io::Result<AssetPath<'static>> {
    let absolute = std::path::absolute(name)?;
    let parent = absolute
        .parent()
        .ok_or_else(|| std::io::Error::other("content path needs a parent directory"))?;
    let filename = absolute
        .file_name()
        .ok_or_else(|| std::io::Error::other("content path needs a filename"))?;
    let source =
        if let Some((existing, _)) = files.iter().find(|(_, directory)| directory == parent) {
            existing.clone()
        } else {
            files.push((source.to_owned(), parent.to_owned()));
            source.to_owned()
        };
    Ok(AssetPath::from_path_buf(PathBuf::from(filename)).with_source(source))
}
impl Plugin for ContentSourcesPlugin {
    fn build(&self, app: &mut App) {
        if let Some(directory) = &self.directory {
            let shared = directory.clone();
            app.register_asset_source(
                "shared",
                AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(shared.clone()))),
            );
        }
        let root = Dir::default();
        for (path, embedded) in nfm_content::bundled_sources() {
            let text = self
                .directory
                .as_ref()
                .and_then(|directory| std::fs::read_to_string(directory.join(path)).ok())
                .unwrap_or_else(|| embedded.to_owned());
            root.insert_asset_text(Path::new(path), &text);
        }
        app.register_asset_source(
            "nfm",
            AssetSourceBuilder::new(move || Box::new(MemoryAssetReader { root: root.clone() })),
        );
        let custom = self.directory.clone().or_else(|| {
            nfm_content::user_data::data_dir()
                .ok()
                .map(|root| root.join("content"))
        });
        if let Some(custom) = custom {
            app.register_asset_source(
                "custom",
                AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(custom.clone()))),
            );
        }
        if let Ok(cache) = nfm_content::user_data::cache_dir() {
            for source in ["received", "received-builtins"] {
                let cache = cache.clone();
                app.register_asset_source(
                    source,
                    AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(cache.clone()))),
                );
            }
        }
        for (name, directory) in &self.files {
            let directory = directory.clone();
            app.register_asset_source(
                name.clone(),
                AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(directory.clone()))),
            );
        }
        app.insert_resource(self.paths.clone());
    }
}
pub(super) struct ContentPlugin;
impl Plugin for ContentPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<CarAsset>()
            .init_asset::<StageAsset>()
            .init_asset::<ObjectAsset>()
            .init_asset_loader::<CarLoader>()
            .init_asset_loader::<StageLoader>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::race::{Race, RacePhase, RacePlugin, RaceSettings};
    use nfm_config::LaunchMode;
    use nfm_sim::player::PlayerSelection;
    use nfm_sim::{input::Input, race::Simulation, roster::PlayerCount};
    use std::time::{Duration, Instant};

    fn app(mut options: RaceOptions) -> App {
        let mut app = App::new();
        let sources = ContentSourcesPlugin::new(&options).unwrap();
        let assets = options.directory.take();
        app.add_plugins(sources)
            .add_plugins((
                MinimalPlugins,
                bevy::asset::AssetPlugin::default(),
                bevy::input::InputPlugin,
            ))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::ZERO,
            ))
            .add_plugins((
                ContentPlugin,
                RacePlugin {
                    launch: LaunchMode::Offline { race: options },
                    assets,
                },
            ));
        app.finish();
        app.cleanup();
        app
    }
    fn wait_for(app: &mut App, done: impl Fn(&World) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            app.update();
            if done(app.world()) {
                return;
            }
            assert!(Instant::now() < deadline, "asset loading timed out");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    #[test]
    fn offline_player_custom_car_loads_under_the_local_asset_root() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let source = format!(
            "[race]\nstage='practice'\nassets='{}'\n[player]\ncar='cars/simple.rad'",
            root.display()
        );
        let mut config = nfm_config::Config::parse_client(&source).unwrap();
        let settings = nfm_config::Settings::parse("nickname='Custom Driver'").unwrap();
        config.player.nickname = settings.nickname;
        let config = config.into_game().unwrap();
        let LaunchMode::Offline { mut race } = config.launch else {
            panic!("offline selection");
        };
        race.directory = config.assets;
        let expected = race.load(PlayerCount::new(1).unwrap()).unwrap();
        let mut app = app(race);
        wait_for(&mut app, World::contains_resource::<Race>);
        let actual = app.world().resource::<Race>();
        assert_eq!(actual.definition.fingerprint(), expected.fingerprint());
        assert_eq!(
            actual.definition.name(nfm_sim::race::PlayerId(0)),
            "Custom Driver"
        );
    }
    #[test]
    fn missing_content_enters_failed_state_without_constructing_a_race() {
        let mut app = app(RaceOptions {
            stage: "missing-local-stage.txt".into(),
            ..default()
        });
        wait_for(&mut app, |world| {
            *world.resource::<State<RacePhase>>().get() == RacePhase::Failed
        });
        assert!(!app.world().contains_resource::<Race>());
    }
    #[test]
    #[ignore = "requires local networking; run just test-game-network"]
    fn network_committed_authority_join_has_no_placeholder_selection_or_agreed_settings() {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let source = format!(
            "[race]\nstage='missing.txt'\ncars=[]\nbots=65535\n[client]\nconnect='{}'",
            socket.local_addr().unwrap()
        );
        let nfm_config::GameConfig { launch, assets, .. } =
            nfm_config::Config::parse_client(&source)
                .unwrap()
                .into_game()
                .unwrap();
        let LaunchMode::ServerBrowser { server } = launch else {
            panic!("directory launch");
        };
        // The browser supplies this handoff only after a room commits its roster.
        let launch = LaunchMode::AuthoritativeJoin { server };
        let mut app = App::new();
        app.add_plugins(ContentSourcesPlugin::for_launch(&launch, assets.clone()).unwrap())
            .add_plugins((
                MinimalPlugins,
                bevy::asset::AssetPlugin::default(),
                bevy::input::InputPlugin,
            ))
            .add_plugins((ContentPlugin, RacePlugin { launch, assets }));
        app.finish();
        app.cleanup();
        app.update();
        app.update();
        assert!(!app.world().contains_resource::<RaceSettings>());
        assert!(!app.world().contains_resource::<Race>());
        assert_eq!(
            *app.world().resource::<State<RacePhase>>().get(),
            RacePhase::Connecting
        );
        assert_eq!(app.world().resource::<SelectionPaths>().cars.len(), 0);
    }
    #[test]
    #[ignore = "requires local networking; run just test-game-network"]
    fn network_casual_guests_load_host_settings_and_join_the_udp_mesh_through_bevy() {
        let options = RaceOptions {
            stage: "8".into(),
            cars: vec!["formula7".into()],
            bots: 2,
            seed: 123,
            tick_hz: 120,
            paint: vec![nfm_sim::definition::CarPaint {
                primary: Some([10, 20, 30]),
                ..default()
            }],
            ai: vec![nfm_sim::ai::config::Profile::default()],
            ..default()
        };
        let selections = selected_players();
        let selected = options.with_players(&selections).unwrap();
        let expected = selected.load(PlayerCount::new(2).unwrap()).unwrap();
        let mut host = app(options.clone());
        host.world_mut()
            .resource_mut::<crate::race::LocalPlayer>()
            .0 = selections[0].clone();
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let invitation = socket.local_addr().unwrap();
        drop(socket);
        host.world_mut().resource_mut::<RacePlugin>().launch = LaunchMode::CasualHost {
            race: options,
            bind: invitation,
            players: PlayerCount::new(2).unwrap(),
            advertise: None,
        };
        host.update();
        assert!(
            !host.world().contains_resource::<Race>(),
            "host waits for player choices"
        );
        let mut guest = app(RaceOptions {
            stage: "missing-local-stage.txt".into(),
            cars: vec!["missing-local-car.rad".into()],
            ..default()
        });
        {
            let mut launch = guest.world_mut().resource_mut::<RacePlugin>();
            launch.launch = LaunchMode::CasualJoin {
                host: invitation,
                bind: None,
                advertise: None,
            };
        }
        guest
            .world_mut()
            .resource_mut::<crate::race::LocalPlayer>()
            .0 = selections[1].clone();
        let mut apps = [host, guest];
        let deadline = Instant::now() + Duration::from_secs(10);
        while !apps.iter().all(|app| {
            app.world()
                .get_resource::<Race>()
                .is_some_and(|race| race.mode.ready())
        }) {
            for app in &mut apps {
                app.update();
            }
            assert!(
                Instant::now() < deadline,
                "host/join Bevy startup timed out"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        for app in &mut apps {
            app.update();
        }
        for (slot, app) in apps.iter().enumerate() {
            assert_eq!(
                *app.world().resource::<State<RacePhase>>().get(),
                RacePhase::Racing
            );
            let race = app.world().resource::<Race>();
            assert_eq!(race.definition.fingerprint(), expected.fingerprint());
            assert_eq!(race.mode.player(), Some(slot));
            assert_eq!(app.world().resource::<RaceSettings>().options, selected);
            assert_eq!(
                race.definition
                    .label(nfm_sim::race::PlayerId(u8::try_from(slot).unwrap())),
                format!("Racer (P{})", slot + 1)
            );
        }
    }
    fn selected_players() -> [nfm_sim::player::PlayerSelection; 2] {
        [[240, 30, 50], [30, 80, 240]].map(|color| nfm_sim::player::PlayerSelection {
            nickname: Some("Racer".into()),
            car: Some("king".into()),
            paint: Some(nfm_sim::definition::CarPaint {
                primary: Some(color),
                ..default()
            }),
        })
    }
    #[test]
    #[ignore = "requires local networking; run just test-game-network"]
    fn network_connected_app_uses_host_selections_before_loading_any_local_race() {
        let host = RaceOptions {
            stage: "8".into(),
            cars: vec!["formula7".into(), "king".into()],
            bots: 1,
            seed: 987,
            tick_hz: 120,
            paint: vec![nfm_sim::definition::CarPaint {
                primary: Some([10, 20, 30]),
                ..default()
            }],
            ai: vec![nfm_sim::ai::config::Profile::default()],
            ..default()
        };
        assert_host_content(&host);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        assert_host_content(&RaceOptions {
            stage: root.join("stages/1.txt").to_string_lossy().into_owned(),
            cars: vec![root.join("cars/simple.rad").to_string_lossy().into_owned()],
            directory: Some(root),
            tick_hz: 60,
            ..default()
        });
    }
    fn assert_host_content(host: &RaceOptions) {
        use nfm_content::manifest::Manifest;
        use nfm_net::{config::MatchConfig, server::Server};
        let humans = PlayerCount::new(1).unwrap();
        let expected = host.load(humans).unwrap();
        let bytes = Manifest::pack(host, humans, host.directory.as_deref())
            .unwrap()
            .encode()
            .unwrap();
        let mut adopted = Manifest::decode(&bytes, humans)
            .unwrap()
            .local_options()
            .unwrap();
        adopted.directory = None;
        let mut server = Server::bind(
            "127.0.0.1:0".parse().unwrap(),
            88,
            MatchConfig {
                players: humans,
                ..default()
            },
        )
        .unwrap();
        let mut app = app(RaceOptions {
            stage: "missing-local-stage.txt".into(),
            cars: vec!["missing-local-car.rad".into()],
            directory: host.directory.clone(),
            ..default()
        });
        {
            let mut launch = app.world_mut().resource_mut::<RacePlugin>();
            launch.launch = LaunchMode::AuthoritativeJoin {
                server: server.local_addr().unwrap(),
            };
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut phases = Vec::new();
        loop {
            server.poll(Instant::now()).unwrap();
            if server.selections().is_some() {
                server
                    .publish_content((*expected).clone(), bytes.clone())
                    .unwrap();
            }
            app.update();
            phases.push(*app.world().resource::<State<RacePhase>>().get());
            if app
                .world()
                .get_resource::<Race>()
                .is_some_and(|race| race.mode.ready())
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "network content startup timed out"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        app.update();
        for expected_phase in [
            RacePhase::Connecting,
            RacePhase::ReceivingSettings,
            RacePhase::Loading,
            RacePhase::Synchronizing,
        ] {
            assert!(
                phases.contains(&expected_phase),
                "missing {expected_phase:?}: {phases:?}"
            );
        }
        assert_eq!(
            *app.world().resource::<State<RacePhase>>().get(),
            RacePhase::Racing
        );
        let race = app.world().resource::<Race>();
        assert_eq!(race.definition.fingerprint(), expected.fingerprint());
        assert_eq!(app.world().resource::<RaceSettings>().options, adopted);
        assert_eq!(
            app.world().resource::<Time<Fixed>>().timestep(),
            Duration::from_secs_f64(1.0 / f64::from(host.tick_hz))
        );
    }
    #[test]
    fn async_content_matches_catalog_and_drives_the_same_race() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for options in [
            RaceOptions {
                stage: "8".into(),
                cars: vec!["formula7".into()],
                tick_hz: 60,
                ..default()
            },
            RaceOptions {
                stage: root
                    .join("assets/stages/1.txt")
                    .to_string_lossy()
                    .into_owned(),
                cars: vec![
                    root.join("assets/cars/simple.rad")
                        .to_string_lossy()
                        .into_owned(),
                ],
                directory: Some(root.join("assets")),
                seed: 42,
                ..default()
            },
            RaceOptions {
                stage: "practice".into(),
                ..default()
            },
        ] {
            let definition = options.load(PlayerCount::new(1).unwrap()).unwrap();
            let mut app = app(options);
            assert!(!app.world().contains_resource::<Race>());
            wait_for(&mut app, World::contains_resource::<Race>);
            app.world_mut().resource_mut::<Race>().start = crate::race::StartSequence::Running;
            assert_eq!(
                app.world().resource::<Race>().definition.fingerprint(),
                definition.fingerprint()
            );
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::ArrowUp);
            app.world_mut().run_schedule(PreUpdate);
            let mut expected = Simulation::from_definition(&definition);
            for _ in 0..60 {
                expected.step([Input::from_bits(Input::UP).unwrap()]);
                app.world_mut().run_schedule(FixedUpdate);
                let deadline = Instant::now() + Duration::from_secs(5);
                while app.world().resource::<Race>().current.frame < expected.snapshot().frame {
                    app.world_mut().run_schedule(PreUpdate);
                    assert!(
                        Instant::now() < deadline,
                        "simulation publication timed out"
                    );
                    std::thread::yield_now();
                }
                assert_eq!(app.world().resource::<Race>().current, expected.snapshot());
            }
        }
    }
    #[test]
    fn solo_and_ai_configs_run_the_local_simulation_without_a_coordinator() {
        for file in ["examples/races/solo.toml", "examples/races/offline.toml"] {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let config = nfm_config::Config::load(&root.join(file)).unwrap();
            assert!(config.client.connect.is_none());
            let definition = config
                .race
                .load(nfm_sim::roster::PlayerCount::new(1).unwrap())
                .unwrap();
            let mut app = app(config.race);
            wait_for(&mut app, World::contains_resource::<Race>);
            app.world_mut().resource_mut::<Race>().start = crate::race::StartSequence::Running;
            let race = app.world().resource::<Race>();
            assert!(matches!(race.mode, crate::race::Mode::Offline(_)));
            assert_eq!(race.current.cars.len(), definition.cars().len());
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::ArrowUp);
            app.world_mut().run_schedule(PreUpdate);
            let mut expected = Simulation::from_definition(&definition);
            for _ in 0..120 {
                expected.step([Input::from_bits(Input::UP).unwrap()]);
                app.world_mut().run_schedule(FixedUpdate);
                let deadline = Instant::now() + Duration::from_secs(5);
                while app.world().resource::<Race>().current.frame < expected.snapshot().frame {
                    app.world_mut().run_schedule(PreUpdate);
                    assert!(
                        Instant::now() < deadline,
                        "simulation publication timed out"
                    );
                    std::thread::yield_now();
                }
                assert_eq!(app.world().resource::<Race>().current, expected.snapshot());
            }
        }
    }
    #[test]
    #[ignore = "requires local networking; run just test-game-network"]
    fn network_server_roster_places_bots_after_all_humans_before_race_start() {
        let options = RaceOptions {
            bots: 1,
            ..default()
        };
        let definition = options
            .load(nfm_sim::roster::PlayerCount::new(2).unwrap())
            .unwrap();
        let bytes = nfm_content::manifest::Manifest::pack(
            &options,
            definition.humans(),
            options.directory.as_deref(),
        )
        .unwrap()
        .encode()
        .unwrap();
        let mut server = nfm_net::server::Server::bind(
            "127.0.0.1:0".parse().unwrap(),
            900,
            nfm_net::config::MatchConfig {
                players: definition.humans(),
                routing: nfm_net::config::Routing::Relay,
                ..default()
            },
        )
        .unwrap();
        let mut other = nfm_net::client::Client::join(
            server.local_addr().unwrap(),
            77,
            PlayerSelection::default(),
        )
        .unwrap();
        let mut app = app(RaceOptions::default());
        app.world_mut().resource_mut::<RacePlugin>().launch = LaunchMode::AuthoritativeJoin {
            server: server.local_addr().unwrap(),
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            other.poll().unwrap();
            server.poll(Instant::now()).unwrap();
            if server.selections().is_some() {
                server
                    .publish_content((*definition).clone(), bytes.clone())
                    .unwrap();
            }
            app.update();
            if let Some(race) = app.world().get_resource::<Race>() {
                assert!(race.error.is_none(), "{:?}", race.error);
                if race.definition.humans().get() == 2 {
                    assert_eq!(race.current.cars.len(), 3);
                    assert_eq!(race.definition.bot_count(), 1);
                    assert!(race.current.cars[2].ai.is_some());
                    assert!(race.current.cars[1].ai.is_none());
                    break;
                }
            }
            assert!(Instant::now() < deadline, "roster negotiation timed out");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    #[test]
    fn handles_cache_cars_and_retain_stage_dependencies() {
        let mut app = app(RaceOptions {
            stage: "1".into(),
            cars: vec!["formula7".into(), "formula7".into()],
            ..default()
        });
        let paths = app.world().resource::<SelectionPaths>().clone();
        let server = app.world().resource::<AssetServer>().clone();
        let first = server.load::<CarAsset>(paths.cars[0].clone());
        let second = server.load::<CarAsset>(paths.cars[1].clone());
        assert_eq!(first.id(), second.id());
        let stage = server.load::<StageAsset>(paths.stage.unwrap());
        wait_for(&mut app, |_| {
            server.is_loaded_with_dependencies(stage.id())
                && server.is_loaded_with_dependencies(first.id())
        });
        let stage = app
            .world()
            .resource::<Assets<StageAsset>>()
            .get(&stage)
            .unwrap();
        assert_ne!(stage.objects, [] as [Handle<ObjectAsset>; 0]);
        let objects = app.world().resource::<Assets<ObjectAsset>>();
        for handle in &stage.objects {
            assert!(!objects.get(handle).unwrap().model.polygons().is_empty());
        }
    }
    #[test]
    fn all_original_assets_match_synchronous_definitions() {
        let mut app = App::new();
        app.add_plugins(ContentSourcesPlugin::new(&RaceOptions::default()).unwrap())
            .add_plugins((
                MinimalPlugins,
                bevy::asset::AssetPlugin::default(),
                ContentPlugin,
            ));
        app.finish();
        app.cleanup();
        let server = app.world().resource::<AssetServer>().clone();
        let stages = (1..=32)
            .map(|stage| server.load::<StageAsset>(format!("nfm://stages/{stage}.txt")))
            .collect::<Vec<_>>();
        let cars = CAR_NAMES
            .iter()
            .map(|name| server.load::<CarAsset>(format!("nfm://models/{name}.rad")))
            .collect::<Vec<_>>();
        wait_for(&mut app, |_| {
            stages
                .iter()
                .all(|handle| server.is_loaded_with_dependencies(handle.id()))
                && cars
                    .iter()
                    .all(|handle| server.is_loaded_with_dependencies(handle.id()))
        });
        let stage_assets = app.world().resource::<Assets<StageAsset>>();
        let car_assets = app.world().resource::<Assets<CarAsset>>();
        for (index, handle) in stages.iter().enumerate() {
            let options = RaceOptions {
                stage: (index + 1).to_string(),
                ..default()
            };
            let baseline = options.selection().unwrap();
            let loaded = options
                .assemble(
                    stage_assets.get(handle).unwrap().track.clone(),
                    vec![car_assets.get(&cars[0]).unwrap().0.clone()],
                    PlayerCount::new(1).unwrap(),
                )
                .unwrap();
            assert_eq!(
                baseline.fingerprint(),
                loaded.fingerprint(),
                "stage {}",
                index + 1
            );
        }
        let catalog = nfm_content::Catalog::embedded();
        for (name, handle) in CAR_NAMES.iter().zip(&cars) {
            let expected = nfm_sim::definition::RaceDefinition::new(
                Track::default(),
                vec![catalog.car(name).unwrap()],
                0,
            )
            .unwrap();
            let loaded = nfm_sim::definition::RaceDefinition::new(
                Track::default(),
                vec![car_assets.get(handle).unwrap().0.clone()],
                0,
            )
            .unwrap();
            assert_eq!(expected.fingerprint(), loaded.fingerprint(), "car {name}");
        }
    }
    #[test]
    fn failed_assets_show_an_error_without_starting_a_simulation_or_exiting() {
        let mut app = app(RaceOptions {
            stage: "255".into(),
            ..default()
        });
        wait_for(&mut app, |world| {
            world
                .resource::<bevy::prelude::State<crate::race::RacePhase>>()
                .get()
                == &crate::race::RacePhase::Failed
        });
        assert!(!app.world().contains_resource::<Race>());
        assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
        assert_ne!(app.world().resource::<crate::race::StartupStatus>().0, "");
    }
}
