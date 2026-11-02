//! Session browsing categories and stable-key history, independent of race settings.
use super::{Page, Selection, campaign::Campaigns, library::Library, network::Choice};
use bevy::prelude::*;
use nfm_content::campaign::Edition;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum TrackGroup {
    #[default]
    Nfm1,
    Nfm2,
    Multiplayer,
    Custom,
}
impl TrackGroup {
    fn slot(self) -> usize {
        self as usize
    }
    fn contains(self, stage: usize) -> bool {
        match self {
            Self::Nfm1 => Edition::Nfm1.index(stage + 1).is_some(),
            Self::Nfm2 => Edition::Nfm2.index(stage + 1).is_some(),
            Self::Multiplayer => {
                stage < 32
                    && Edition::Nfm1.index(stage + 1).is_none()
                    && Edition::Nfm2.index(stage + 1).is_none()
            }
            Self::Custom => stage >= 32,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Nfm1 => "NFM 1",
            Self::Nfm2 => "NFM 2",
            Self::Multiplayer => "Multiplayer",
            Self::Custom => "Custom",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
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
        if self == Self::Nfm { "NFM" } else { "Custom" }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct History {
    track_group: TrackGroup,
    car_group: CarGroup,
    tracks: std::collections::BTreeMap<TrackGroup, String>,
    cars: std::collections::BTreeMap<CarGroup, String>,
    paints: std::collections::BTreeMap<String, nfm_sim::definition::CarPaint>,
}
#[derive(Resource, Default)]
pub(super) struct Browser {
    saved: History,
}
impl Browser {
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
            self.restore_paint(selection, library);
        }
        self.align(*selection);
    }
    pub fn align(&mut self, selection: Selection) {
        if !self.saved.track_group.contains(selection.stage) {
            self.saved.track_group = if selection.stage >= 32 {
                TrackGroup::Custom
            } else if TrackGroup::Multiplayer.contains(selection.stage) {
                TrackGroup::Multiplayer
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
    }
    pub fn items(
        &self,
        page: Page,
        library: &Library,
        campaigns: &Campaigns,
        choice: Choice,
    ) -> Vec<usize> {
        let campaign = choice
            .is_campaign()
            .then(|| campaigns.selected(choice))
            .flatten();
        match page {
            Page::Cars => (0..library.cars.len())
                .filter(|&car| {
                    campaign.map_or_else(
                        || self.saved.car_group.contains(car),
                        |campaign| {
                            campaign.car_available(
                                &library.cars[car].key,
                                campaigns.progress.completed_campaign(campaign),
                            )
                        },
                    )
                })
                .collect(),
            _ => {
                if let Some(campaign) = campaigns.selected(choice) {
                    campaign
                        .stages
                        .iter()
                        .filter_map(|s| library.stages.iter().position(|e| e.key == s.track))
                        .collect()
                } else {
                    (0..library.stages.len())
                        .filter(|&stage| self.saved.track_group.contains(stage))
                        .collect()
                }
            }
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
        &mut self,
        selection: &mut Selection,
        page: Page,
        next: bool,
        library: &Library,
        campaigns: &Campaigns,
        choice: Choice,
    ) {
        self.capture(*selection, library);
        if let Some(target) = self.adjacent(*selection, page, next, library, campaigns, choice) {
            if page == Page::Cars {
                selection.car = target;
                self.restore_paint(selection, library);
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
        library: &Library,
        campaigns: &mut Campaigns,
        choice: Choice,
    ) {
        if choice.is_campaign() {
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
            let groups = [
                TrackGroup::Nfm1,
                TrackGroup::Nfm2,
                TrackGroup::Multiplayer,
                TrackGroup::Custom,
            ];
            self.saved.track_group = groups[(self.saved.track_group.slot() + 1) % groups.len()];
            if campaigns
                .preset
                .is_some_and(|edition| match self.saved.track_group {
                    TrackGroup::Nfm1 => edition != Edition::Nfm1,
                    TrackGroup::Nfm2 => edition != Edition::Nfm2,
                    TrackGroup::Multiplayer | TrackGroup::Custom => true,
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
                self.restore_paint(selection, library);
            } else {
                selection.stage = index;
            }
        }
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
        if let Some(entry) = library.cars.get(selection.car) {
            if let Some(paint) = selection.paint {
                self.saved.paints.insert(entry.key.clone(), paint);
            } else {
                self.saved.paints.remove(&entry.key);
            }
        }
    }
    fn restore_paint(&self, selection: &mut Selection, library: &Library) {
        selection.paint = library
            .cars
            .get(selection.car)
            .and_then(|entry| self.saved.paints.get(&entry.key))
            .copied();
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
) {
    let (selection, page) = menu;
    if selection.is_changed() && !browser.empty(*page, &library, &campaigns, network.choice) {
        browser.align(*selection);
        browser.capture(*selection, &library);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn categories_wrap_and_preserve_a_selection_in_each_group() {
        let library = Library::new(Some(std::path::Path::new("/nonexistent")));
        let mut campaigns = Campaigns::default();
        let mut browser = Browser::default();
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
        selection.stage = 26; // The NFM 2 group's last campaign track.
        browser.category(
            &mut selection,
            Page::Tracks,
            &library,
            &mut campaigns,
            Choice::Freeplay,
        );
        assert_eq!(browser.groups().0, TrackGroup::Multiplayer);
        assert_eq!(selection.stage, 27);
        selection.stage = 31; // Remember a separate multiplayer selection.
        browser.category(
            &mut selection,
            Page::Tracks,
            &library,
            &mut campaigns,
            Choice::Freeplay,
        );
        assert!(browser.empty(Page::Tracks, &library, &campaigns, Choice::Freeplay));
        browser.category(
            &mut selection,
            Page::Tracks,
            &library,
            &mut campaigns,
            Choice::Freeplay,
        );
        assert_eq!(selection.stage, 26);
        browser.category(
            &mut selection,
            Page::Tracks,
            &library,
            &mut campaigns,
            Choice::Freeplay,
        );
        assert_eq!(selection.stage, 26);
        browser.category(
            &mut selection,
            Page::Tracks,
            &library,
            &mut campaigns,
            Choice::Freeplay,
        );
        assert_eq!(selection.stage, 31);
        browser.category(
            &mut selection,
            Page::Cars,
            &library,
            &mut campaigns,
            Choice::Freeplay,
        );
        assert!(browser.empty(Page::Cars, &library, &campaigns, Choice::Freeplay));
        browser.category(
            &mut selection,
            Page::Cars,
            &library,
            &mut campaigns,
            Choice::Freeplay,
        );
        assert_eq!(selection.car, 0);
    }
    #[test]
    fn campaign_locks_survive_category_navigation() {
        let library = Library::new(Some(std::path::Path::new("/nonexistent")));
        let mut campaigns = Campaigns::default();
        let mut browser = Browser::default();
        let mut selection = Selection::default();
        for page in [Page::Tracks, Page::Cars] {
            browser.category(&mut selection, page, &library, &mut campaigns, Choice::Nfm1);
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

#[cfg(test)]
mod multiplayer_category_tests {
    use super::*;
    #[test]
    fn multiplayer_bonus_tracks_are_outside_both_campaign_categories() {
        for index in 0..32 {
            let multiplayer = TrackGroup::Multiplayer.contains(index);
            assert_eq!(multiplayer, (27..32).contains(&index));
            if multiplayer {
                assert!(!TrackGroup::Nfm1.contains(index));
                assert!(!TrackGroup::Nfm2.contains(index));
            }
        }
        assert!(TrackGroup::Nfm1.contains(26));
        assert!(TrackGroup::Nfm2.contains(26));
        let mut browser = Browser::default();
        browser.align(Selection {
            stage: 31,
            ..Default::default()
        });
        assert_eq!(browser.groups().0, TrackGroup::Multiplayer);
        assert_eq!(browser.label(Page::Tracks, Choice::Freeplay), "Multiplayer");
    }
}
