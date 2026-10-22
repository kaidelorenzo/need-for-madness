//! Local browsing categories and stable-key preferences, independent of race settings.
use super::{Page, Selection, campaign::Campaigns, library::Library, network::Choice};
use bevy::prelude::*;
use nfm_content::{campaign::Edition, user_data};
use std::path::PathBuf;

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub(super) enum TrackGroup {
    #[default]
    Nfm1,
    Nfm2,
    Custom,
}
impl TrackGroup {
    fn slot(self) -> usize {
        self as usize
    }
    fn contains(self, stage: usize) -> bool {
        match self {
            Self::Nfm1 => Edition::Nfm1.index(stage + 1).is_some(),
            Self::Nfm2 => (10..32).contains(&stage),
            Self::Custom => stage >= 32,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Nfm1 => "NFM1",
            Self::Nfm2 => "NFM2",
            Self::Custom => "CUSTOM",
        }
    }
}
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub(super) enum CarGroup {
    #[default]
    Nfm,
    Custom,
}
impl CarGroup {
    fn contains(self, car: usize) -> bool {
        (car >= 16) == (self == Self::Custom)
    }
    fn label(self) -> &'static str {
        if self == Self::Nfm { "NFM" } else { "CUSTOM" }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Saved {
    track_group: TrackGroup,
    car_group: CarGroup,
    tracks: std::collections::BTreeMap<TrackGroup, String>,
    cars: std::collections::BTreeMap<CarGroup, String>,
    paint: Option<nfm_sim::definition::CarPaint>,
}
#[derive(Resource)]
pub(super) struct Browser {
    saved: Saved,
    path: Option<PathBuf>,
    writable: bool,
    dirty: bool,
    elapsed: f32,
    pub error: Option<String>,
}
impl Default for Browser {
    fn default() -> Self {
        match user_data::data_dir() {
            Ok(root) => Self::open(root.join("menu.toml")),
            Err(error) => {
                let mut browser = Self::memory();
                browser.error = Some(error.to_string());
                browser
            }
        }
    }
}
impl Browser {
    pub fn memory() -> Self {
        Self {
            saved: Saved::default(),
            path: None,
            writable: true,
            dirty: false,
            elapsed: 0.0,
            error: None,
        }
    }
    pub(super) fn open(path: PathBuf) -> Self {
        let result = match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).map_err(std::io::Error::other),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Saved::default()),
            Err(error) => Err(error),
        };
        let mut browser = Self::memory();
        browser.path = Some(path);
        match result {
            Ok(saved) => browser.saved = saved,
            Err(error) => {
                browser.error = Some(error.to_string());
                browser.writable = false;
            }
        }
        browser
    }
    pub fn groups(&self) -> (TrackGroup, CarGroup) {
        (self.saved.track_group, self.saved.car_group)
    }
    pub fn restore(&mut self, selection: &mut Selection, library: &Library) {
        if let Some(key) = self.saved.tracks.get(&self.saved.track_group)
            && let Some(index) = library.stages.iter().position(|entry| &entry.key == key)
            && self.saved.track_group.contains(index)
        {
            selection.stage = index;
        }
        if let Some(key) = self.saved.cars.get(&self.saved.car_group)
            && let Some(index) = library.local_car_index(key)
            && self.saved.car_group.contains(index)
        {
            selection.car = index;
        }
        if !self.saved.cars.is_empty() {
            selection.paint = self.saved.paint;
        }
        self.align(*selection);
    }
    pub fn align(&mut self, selection: Selection) {
        let previous = self.groups();
        if !self.saved.track_group.contains(selection.stage) {
            self.saved.track_group = if selection.stage >= 32 {
                TrackGroup::Custom
            } else if selection.stage >= 10 {
                TrackGroup::Nfm2
            } else {
                TrackGroup::Nfm1
            };
        }
        if !self.saved.car_group.contains(selection.car) {
            self.saved.car_group = if selection.car >= 16 {
                CarGroup::Custom
            } else {
                CarGroup::Nfm
            };
        }
        if previous != self.groups() {
            self.dirty = true;
            self.elapsed = 0.0;
        }
    }
    pub fn items(
        &self,
        page: Page,
        library: &Library,
        campaigns: &Campaigns,
        choice: Choice,
    ) -> Vec<usize> {
        let campaign = choice.edition();
        match page {
            Page::Cars => (0..library.cars.len())
                .filter(|&car| {
                    campaign.map_or_else(
                        || self.saved.car_group.contains(car),
                        |edition| edition.car_available(car, campaigns.progress.completed(edition)),
                    )
                })
                .collect(),
            _ => (0..library.stages.len())
                .filter(|&stage| {
                    if let Some(edition) = campaigns.edition(choice) {
                        edition.index(stage + 1).is_some()
                    } else {
                        self.saved.track_group.contains(stage)
                    }
                })
                .collect(),
        }
    }
    pub fn empty(
        &self,
        page: Page,
        library: &Library,
        campaigns: &Campaigns,
        choice: Choice,
    ) -> bool {
        matches!(page, Page::Tracks | Page::Cars | Page::Lobby)
            && self.items(page, library, campaigns, choice).is_empty()
    }
    pub fn cycle(
        &self,
        selection: &mut Selection,
        page: Page,
        next: bool,
        library: &Library,
        campaigns: &Campaigns,
        choice: Choice,
    ) {
        if let Some(target) = self.adjacent(*selection, page, next, library, campaigns, choice) {
            if page == Page::Cars {
                selection.car = target;
            } else {
                selection.stage = target;
            }
        }
    }
    pub fn adjacent(
        &self,
        selection: Selection,
        page: Page,
        next: bool,
        library: &Library,
        campaigns: &Campaigns,
        choice: Choice,
    ) -> Option<usize> {
        let items = self.items(page, library, campaigns, choice);
        if items.is_empty() {
            return None;
        }
        let current = if page == Page::Cars {
            selection.car
        } else {
            selection.stage
        };
        let Some(slot) = items.iter().position(|index| *index == current) else {
            return items.first().copied();
        };
        let target = if page == Page::Cars {
            (slot + if next { 1 } else { items.len() - 1 }) % items.len()
        } else if next {
            slot + 1
        } else {
            slot.checked_sub(1)?
        };
        items.get(target).copied().filter(|index| *index != current)
    }
    pub fn category(
        &mut self,
        selection: &mut Selection,
        page: Page,
        next: bool,
        library: &Library,
        campaigns: &mut Campaigns,
        choice: Choice,
    ) {
        if choice.edition().is_some() {
            return;
        }
        self.capture(*selection, library);
        let key = if page == Page::Cars {
            self.saved.car_group = if self.saved.car_group == CarGroup::Nfm {
                CarGroup::Custom
            } else {
                CarGroup::Nfm
            };
            self.saved.cars.get(&self.saved.car_group).cloned()
        } else {
            let groups = [TrackGroup::Nfm1, TrackGroup::Nfm2, TrackGroup::Custom];
            self.saved.track_group =
                groups[(self.saved.track_group.slot() + if next { 1 } else { 2 }) % 3];
            if campaigns
                .preset
                .is_some_and(|edition| match self.saved.track_group {
                    TrackGroup::Nfm1 => edition != Edition::Nfm1,
                    TrackGroup::Nfm2 => edition != Edition::Nfm2,
                    TrackGroup::Custom => true,
                })
            {
                campaigns.preset = None;
            }
            self.saved.tracks.get(&self.saved.track_group).cloned()
        };
        let items = self.items(page, library, campaigns, choice);
        let entries = if page == Page::Cars {
            &library.cars
        } else {
            &library.stages
        };
        if let Some(index) = items
            .iter()
            .copied()
            .find(|&i| key.as_ref().is_some_and(|key| entries[i].key == *key))
            .or_else(|| items.first().copied())
        {
            if page == Page::Cars {
                selection.car = index;
            } else {
                selection.stage = index;
            }
        }
        self.dirty = true;
        self.elapsed = 0.0;
    }
    fn capture(&mut self, selection: Selection, library: &Library) {
        if let Some(entry) = library.stages.get(selection.stage)
            && self.saved.track_group.contains(selection.stage)
        {
            self.saved
                .tracks
                .insert(self.saved.track_group, entry.key.clone());
        }
        if let Some(entry) = library.cars.get(selection.car)
            && self.saved.car_group.contains(selection.car)
        {
            self.saved
                .cars
                .insert(self.saved.car_group, entry.key.clone());
        }
        self.saved.paint = selection.paint;
    }
    fn save(&mut self) {
        if !self.dirty || !self.writable {
            return;
        }
        if let Some(path) = &self.path {
            let result = toml::to_string(&self.saved)
                .map_err(std::io::Error::other)
                .and_then(|text| user_data::atomic_write(path, text.as_bytes()));
            self.error = result.err().map(|error| error.to_string());
        }
        self.dirty = false;
    }
    pub fn label(&self, page: Page, choice: Choice) -> &'static str {
        if page == Page::Cars {
            self.saved.car_group.label()
        } else {
            choice
                .edition()
                .map_or(self.saved.track_group.label(), Edition::label)
        }
    }
    pub fn context(
        &self,
        page: Page,
        selection: Selection,
        library: &Library,
        campaigns: &Campaigns,
        choice: Choice,
    ) -> String {
        let items = self.items(page, library, campaigns, choice);
        let car = page == Page::Cars;
        let label = self.label(page, choice);
        let current = if car { selection.car } else { selection.stage };
        format!(
            "{} / {} / {} OF {}",
            if car {
                "CHOOSE YOUR CAR"
            } else {
                "CHOOSE A TRACK"
            },
            label,
            items
                .iter()
                .position(|index| *index == current)
                .map_or(0, |slot| slot + 1),
            items.len()
        )
    }
}
pub(super) fn remember(
    mut browser: ResMut<Browser>,
    menu: (Res<Selection>, Res<Page>),
    library: Res<Library>,
    campaigns: Res<Campaigns>,
    network: Res<super::network::NetworkMenu>,
    time: Res<Time>,
    mut exit: MessageReader<AppExit>,
) {
    let (selection, page) = menu;
    if selection.is_changed() && !browser.empty(*page, &library, &campaigns, network.choice) {
        let before = browser.saved.clone();
        browser.align(*selection);
        browser.capture(*selection, &library);
        if browser.saved != before {
            browser.dirty = true;
            browser.elapsed = 0.0;
        }
    }
    browser.elapsed += time.delta_secs();
    if browser.elapsed >= 0.5 || exit.read().next().is_some() {
        browser.save();
    }
}
pub(super) fn flush(mut browser: ResMut<Browser>) {
    browser.save();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn categories_wrap_and_preserve_a_selection_in_each_group() {
        let library = Library::new(Some(std::path::Path::new("/nonexistent")));
        let mut campaigns = Campaigns::default();
        let mut browser = Browser::memory();
        let mut selection = Selection::default();
        browser.cycle(
            &mut selection,
            Page::Tracks,
            false,
            &library,
            &campaigns,
            Choice::Freeplay,
        );
        assert_eq!(selection.stage, 0); // Track navigation stops at the boundary.
        selection.stage = 26; // The shared final party belongs to both editions.
        browser.category(
            &mut selection,
            Page::Tracks,
            true,
            &library,
            &mut campaigns,
            Choice::Freeplay,
        );
        assert_eq!(selection.stage, 10);
        browser.cycle(
            &mut selection,
            Page::Tracks,
            false,
            &library,
            &campaigns,
            Choice::Freeplay,
        );
        assert_eq!(selection.stage, 10);
        selection.stage = 31; // Multiplayer bonus tracks remain accessible.
        browser.category(
            &mut selection,
            Page::Tracks,
            true,
            &library,
            &mut campaigns,
            Choice::Freeplay,
        );
        assert!(browser.empty(Page::Tracks, &library, &campaigns, Choice::Freeplay));
        browser.category(
            &mut selection,
            Page::Tracks,
            true,
            &library,
            &mut campaigns,
            Choice::Freeplay,
        );
        assert_eq!(selection.stage, 26);
        browser.category(
            &mut selection,
            Page::Tracks,
            true,
            &library,
            &mut campaigns,
            Choice::Freeplay,
        );
        assert_eq!(selection.stage, 31);
        browser.category(
            &mut selection,
            Page::Cars,
            true,
            &library,
            &mut campaigns,
            Choice::Freeplay,
        );
        assert!(browser.empty(Page::Cars, &library, &campaigns, Choice::Freeplay));
        browser.category(
            &mut selection,
            Page::Cars,
            false,
            &library,
            &mut campaigns,
            Choice::Freeplay,
        );
        assert_eq!(selection.car, 0);
    }
    #[test]
    fn preferences_use_stable_keys_preserve_colors_and_protect_invalid_saves() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("menu.toml");
        let mut library = Library::new(Some(directory.path()));
        library.stages.push(super::super::library::Entry {
            key: "tracks/course.txt".into(),
            label: "Course".into(),
            spec: None,
            path: None,
        });
        library.cars.push(super::super::library::Entry {
            key: "cars/car.rad".into(),
            label: "Car".into(),
            spec: None,
            path: None,
        });
        let mut browser = Browser::open(path.clone());
        let mut selection = Selection {
            stage: 32,
            car: 16,
            ..default()
        };
        selection.cycle_paint();
        browser.align(selection);
        browser.capture(selection, &library);
        browser.dirty = true;
        browser.save();
        assert!(browser.error.is_none());
        // Discovery order may change between launches; save keys rather than indexes.
        library.stages.push(super::super::library::Entry {
            key: "tracks/another.txt".into(),
            label: "Another".into(),
            spec: None,
            path: None,
        });
        library.stages.swap(32, 33);
        let mut restored = Selection::default();
        Browser::open(path.clone()).restore(&mut restored, &library);
        assert_eq!(
            restored,
            Selection {
                stage: 33,
                ..selection
            }
        );
        library.stages.truncate(32);
        library.cars.truncate(16);
        let mut fallback = Selection::default();
        Browser::open(path.clone()).restore(&mut fallback, &library);
        assert_eq!(fallback.stage, 0);
        assert_eq!(fallback.car, 0);
        std::fs::write(&path, "broken = [").unwrap();
        let mut invalid = Browser::open(path.clone());
        invalid.dirty = true;
        invalid.save();
        assert!(invalid.error.is_some());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "broken = [");
    }
    #[test]
    fn campaign_locks_survive_category_navigation() {
        let library = Library::new(Some(std::path::Path::new("/nonexistent")));
        let mut campaigns = Campaigns::default();
        let mut browser = Browser::memory();
        let mut selection = Selection::default();
        for page in [Page::Tracks, Page::Cars] {
            browser.category(
                &mut selection,
                page,
                true,
                &library,
                &mut campaigns,
                Choice::Nfm1,
            );
            assert!(!browser.empty(page, &library, &campaigns, Choice::Nfm1));
        }
        assert_eq!(browser.groups(), (TrackGroup::Nfm1, CarGroup::Nfm));
        assert_eq!(
            browser.items(Page::Tracks, &library, &campaigns, Choice::Nfm1),
            (0..Edition::Nfm1.len())
                .map(|index| Edition::Nfm1.stage(index).unwrap() - 1)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            browser.items(Page::Cars, &library, &campaigns, Choice::Nfm1),
            vec![0, 1, 2, 3, 4]
        );
    }
}
