//! The Settings widgets keep their layout and prepared text between visits.
use super::{
    Button, Caption, Control, Pressed, Spec, TabIndex, View, refresh_caption, screens,
    spawn_control, spawn_root,
};
use crate::menu::settings::Values;
use bevy::prelude::*;

#[derive(Resource)]
pub(super) struct SettingsControls {
    root: Entity,
    buttons: Vec<Entity>,
    specs: Vec<Spec>,
}

impl SettingsControls {
    pub(super) fn spawn(commands: &mut Commands, values: &Values) -> Self {
        // Hidden nodes still receive layout and text preparation.
        let root = spawn_root(commands).insert(Visibility::Hidden).id();
        let specs = screens::settings_specs(values, UVec2::ZERO);
        let buttons = specs
            .iter()
            .enumerate()
            .map(|(index, spec)| {
                let button = spawn_control(commands, root, index, spec, View::Settings);
                deactivate(commands, button);
                button
            })
            .collect();
        Self {
            root,
            buttons,
            specs,
        }
    }

    pub(super) fn initial_focus(&self) -> Option<Entity> {
        self.buttons.first().copied()
    }

    pub(super) fn show(
        &mut self,
        commands: &mut Commands,
        specs: &[Spec],
        captions: &Query<(Entity, &Caption)>,
    ) -> Vec<Entity> {
        self.update(commands, specs, captions);
        commands.entity(self.root).insert(Visibility::Inherited);
        for (index, (&button, spec)) in self.buttons.iter().zip(specs).enumerate() {
            commands.entity(button).insert((
                Control {
                    intent: spec.intent,
                    view: View::Settings,
                    enabled: spec.enabled,
                    back: spec.back,
                },
                TabIndex(i32::try_from(index).expect("small menu")),
                Button,
            ));
        }
        self.buttons.clone()
    }

    pub(super) fn update(
        &mut self,
        commands: &mut Commands,
        specs: &[Spec],
        captions: &Query<(Entity, &Caption)>,
    ) {
        // Settings has a fixed set of enabled controls. Only their labels change.
        for ((&button, old), spec) in self.buttons.iter().zip(&mut self.specs).zip(specs) {
            if old.label != spec.label {
                refresh_caption(commands, captions, button, spec);
                old.label.clone_from(&spec.label);
            }
        }
    }

    pub(super) fn hide(&self, commands: &mut Commands) {
        commands.entity(self.root).insert(Visibility::Hidden);
        for &button in &self.buttons {
            deactivate(commands, button);
        }
    }
}

fn deactivate(commands: &mut Commands, button: Entity) {
    // Native tab navigation and the game's keyboard and controller queries
    // must only see the active layer.
    commands
        .entity(button)
        .remove::<(Control, TabIndex, Button, Pressed)>();
}
