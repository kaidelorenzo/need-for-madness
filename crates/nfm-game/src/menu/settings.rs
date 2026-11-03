//! Local preferences and a modal keyboard/controller settings page.
//! New races use the local tick-rate preference; connected rooms retain their agreed rules.
#![allow(clippy::needless_pass_by_value)]
mod storage;
mod view;
use bevy::prelude::*;
pub(crate) use storage::Store;

#[derive(Resource, Clone, Debug, PartialEq, Deref, DerefMut)]
pub(crate) struct Values(pub nfm_config::Settings);
/// Explicit launch files keep their own rate for this session.
#[derive(Resource, Default)]
pub(crate) struct LaunchRate(pub Option<u32>);
impl Values {
    pub fn new(settings: nfm_config::Settings) -> Self {
        Self(settings)
    }
    pub fn music_volume(&self) -> f32 {
        if self.music.enabled {
            self.music.volume
        } else {
            0.0
        }
    }
    pub fn effects_volume(&self) -> f32 {
        if self.effects.enabled {
            self.effects.volume
        } else {
            0.0
        }
    }
    fn adjust(&mut self, row: Row, next: bool) {
        let step = if next { 1.0 } else { -1.0 };
        match row {
            Row::Fullscreen => self.display.fullscreen = !self.display.fullscreen,
            Row::Hdr => self.display.hdr = !self.display.hdr,
            Row::Msaa => {
                self.display.msaa = match self.display.msaa {
                    nfm_config::MsaaSamples::Two => nfm_config::MsaaSamples::Four,
                    nfm_config::MsaaSamples::Four => nfm_config::MsaaSamples::Two,
                };
            }
            Row::Music => {
                self.music.volume =
                    ((self.music_volume() * 20.0).round() + step).clamp(0.0, 20.0) / 20.0;
                self.music.enabled = true;
            }
            Row::Effects => {
                self.effects.volume =
                    ((self.effects_volume() * 20.0).round() + step).clamp(0.0, 20.0) / 20.0;
                self.effects.enabled = true;
            }
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Row {
    #[default]
    Fullscreen,
    Hdr,
    Msaa,
    Music,
    Effects,
}
impl Row {
    pub(super) const ALL: [Self; 5] = [
        Self::Fullscreen,
        Self::Hdr,
        Self::Msaa,
        Self::Music,
        Self::Effects,
    ];
}
#[derive(Resource, Default)]
pub(crate) struct Panel {
    pub open: bool,
    pub tick_rate: String,
}
impl Panel {
    pub fn show(&mut self) {
        self.open = true;
    }
}
pub(super) fn install(app: &mut App) {
    if !app.world().contains_resource::<Values>() {
        app.insert_resource(Values::new(nfm_config::Settings::default()));
    }
    app.add_message::<Change>()
        .init_resource::<LaunchRate>()
        .init_resource::<Panel>()
        .init_resource::<Store>()
        .add_systems(Startup, view::spawn)
        .add_systems(
            Update,
            (
                input
                    .after(super::actions::apply)
                    .after(crate::race::handle_controls),
                view::update,
            )
                .chain(),
        )
        .add_systems(PostUpdate, view::apply)
        .add_systems(OnEnter(crate::race::RacePhase::Menu), close)
        .add_systems(OnExit(crate::race::RacePhase::Menu), close);
}
#[derive(Message, Clone, Copy)]
pub(super) enum Change {
    Adjust(Row, bool),
    Back,
}
pub(super) fn input(
    mut changes: MessageReader<Change>,
    mut panel: ResMut<Panel>,
    mut values: ResMut<Values>,
    mut store: ResMut<Store>,
) {
    if !panel.open {
        changes.clear();
        return;
    }
    for change in changes.read() {
        let Change::Adjust(row, next) = *change else {
            panel.open = false;
            return;
        };
        let mut updated = values.clone();
        updated.adjust(row, next);
        if *values != updated {
            store.save(&updated);
        }
        values.set_if_neq(updated);
    }
}

fn close(mut panel: ResMut<Panel>) {
    panel.open = false;
}
