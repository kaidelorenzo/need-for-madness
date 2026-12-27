//! Native Bevy text editing with the window-bound clipboard adapter.
use super::{Page, network::NetworkMenu};
use bevy::{
    prelude::*,
    text::{EditableText, FontCx, LayoutCx, TextEdit},
};

#[derive(Component)]
pub(super) struct Field(pub String);

pub(super) fn limit(page: Page) -> usize {
    match page {
        Page::Paint => 7,
        Page::Nickname => 24,
        Page::Timing(_) => 10,
        Page::Address => 320,
        _ => 128,
    }
}
fn value<'a>(
    page: Page,
    network: &'a mut NetworkMenu,
    paint: &'a mut super::paint::Editor,
    settings: &'a mut super::settings::Panel,
) -> &'a mut String {
    match page {
        Page::Address => &mut network.address,
        Page::RoomKey => &mut network.room_key,
        Page::Paint => &mut paint.hex,
        Page::Timing(_) => &mut settings.timing,
        _ => &mut network.nickname,
    }
}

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
    mut paint: ResMut<super::paint::Editor>,
    mut settings: ResMut<super::settings::Panel>,
    mut fields: Query<(&mut EditableText, &mut Field)>,
    mut editing: Editing,
    mut actions: MessageWriter<super::Action>,
) {
    let Some(network) = network
        .as_deref_mut()
        .filter(|_| page.as_deref().is_some_and(|page| page.accepts_text()))
    else {
        return;
    };
    let page = **page.as_ref().unwrap();
    for (mut text, mut field) in &mut fields {
        let source = value(page, network, &mut paint, &mut settings);
        if field.0 != *source {
            text.editor_mut().set_text(source);
            text.pending_edits.clear();
            text.queue_edit(TextEdit::TextEnd(false));
            field.0.clone_from(source);
        }
        let error = editing.apply(&mut text).err();
        let entered = text.value().to_string();
        if entered != *value(page, network, &mut paint, &mut settings) {
            if page == Page::Address {
                network.cancel_connection();
            }
            value(page, network, &mut paint, &mut settings).clone_from(&entered);
            field.0 = entered;
            network.error = None;
            if page == Page::Paint
                && let Some(color) = paint.parsed()
            {
                actions.write(super::Action::PaintHex(color));
            }
        }
        if let Some(error) = error {
            network.error = Some(format!("Clipboard unavailable: {error}"));
        }
    }
}
