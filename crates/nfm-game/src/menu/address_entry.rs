//! Native Bevy text editing with the window-bound clipboard adapter.
use super::{Page, network::NetworkMenu};
use bevy::{
    prelude::*,
    text::{EditableText, FontCx, LayoutCx, TextEdit},
};

#[derive(Component)]
pub(super) struct Field(pub String);

pub(super) fn install(app: &mut App) {
    if !app.is_plugin_added::<bevy::text::TextPlugin>() {
        app.add_plugins(bevy::text::TextPlugin);
    }
    if !app.is_plugin_added::<bevy::ui_widgets::TextInputPlugin>() {
        app.add_plugins(bevy::ui_widgets::TextInputPlugin);
    }
    app.init_resource::<bevy::ui::UiScale>()
        .init_resource::<bevy::picking::events::PointerState>()
        .add_message::<bevy::window::Ime>()
        .add_message::<bevy::picking::events::PointerRelease>()
        .add_systems(
            Update,
            update
                .before(super::input::read)
                .before(super::network::poll),
        );
}

#[derive(bevy::ecs::system::SystemParam)]
struct Editing<'w> {
    fonts: ResMut<'w, FontCx>,
    layout: ResMut<'w, LayoutCx>,
    buffer: ResMut<'w, bevy::clipboard::Clipboard>,
    clipboard: NonSendMut<'w, crate::clipboard::Clipboard>,
}
impl Editing<'_> {
    fn apply(&mut self, text: &mut EditableText) -> Result<(), String> {
        // Apply in order: e.g. Select All then Copy in one frame must copy the
        // new selection. Only clipboard I/O differs from Bevy's normal editor.
        let edits = std::mem::take(&mut text.pending_edits);
        for edit in edits {
            let edit = match edit {
                TextEdit::Copy | TextEdit::Cut => {
                    let cut = matches!(edit, TextEdit::Cut);
                    let Some(selection) = text.editor().selected_text() else {
                        continue;
                    };
                    self.clipboard.set_text(selection.to_owned())?;
                    if cut {
                        TextEdit::Delete
                    } else {
                        continue;
                    }
                }
                TextEdit::Paste => TextEdit::Insert(
                    self.clipboard
                        .read()?
                        .chars()
                        .filter(|c| !c.is_control())
                        .collect::<String>()
                        .into(),
                ),
                other => other,
            };
            text.queue_edit(edit);
            text.apply_pending_edits(&mut self.fonts, &mut self.layout.0, &mut self.buffer, |c| {
                !c.is_control()
            });
        }
        Ok(())
    }
}
#[expect(clippy::needless_pass_by_value, reason = "Bevy system parameters")]
fn update(
    page: Option<Res<Page>>,
    mut network: Option<ResMut<NetworkMenu>>,
    mut fields: Query<(&mut EditableText, &mut Field)>,
    mut editing: Editing,
) {
    let Some(network) = network
        .as_deref_mut()
        .filter(|_| page.as_deref() == Some(&Page::Address))
    else {
        return;
    };
    for (mut text, mut field) in &mut fields {
        if field.0 != network.address {
            text.editor_mut().set_text(&network.address);
            text.pending_edits.clear();
            text.queue_edit(TextEdit::TextEnd(false));
            field.0.clone_from(&network.address);
        }
        if let Err(error) = editing.apply(&mut text) {
            network.error = Some(format!("Clipboard unavailable: {error}"));
        }
        let value = text.value().to_string();
        if value != network.address {
            network.cancel_connection();
            network.address.clone_from(&value);
            field.0 = value;
            network.error = None;
        }
    }
}
