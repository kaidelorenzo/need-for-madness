//! Session-only paint editing. Missing channels retain every authored face color.
use bevy::prelude::*;
use nfm_sim::definition::CarPaint;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Channel {
    #[default]
    Primary,
    Secondary,
}
impl Channel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Primary => "Primary",
            Self::Secondary => "Secondary",
        }
    }
    pub fn color(self, paint: CarPaint) -> Option<[u8; 3]> {
        match self {
            Self::Primary => paint.primary,
            Self::Secondary => paint.secondary,
        }
    }
    pub fn set(self, paint: &mut CarPaint, color: Option<[u8; 3]>) {
        match self {
            Self::Primary => paint.primary = color,
            Self::Secondary => paint.secondary = color,
        }
    }
    pub fn describe(self, paint: Option<CarPaint>) -> String {
        self.color(paint.unwrap_or_default())
            .map_or_else(|| "Original".into(), hex)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Component {
    Red,
    Green,
    Blue,
}
impl Component {
    pub const ALL: [Self; 3] = [Self::Red, Self::Green, Self::Blue];
    pub fn label(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Green => "Green",
            Self::Blue => "Blue",
        }
    }
    pub fn index(self) -> usize {
        match self {
            Self::Red => 0,
            Self::Green => 1,
            Self::Blue => 2,
        }
    }
}
#[derive(Resource, Default)]
pub(super) struct Editor {
    pub channel: Channel,
    pub hex: String,
    original: CarPaint,
}
impl Editor {
    pub fn title(&self, paint: Option<CarPaint>) -> String {
        format!(
            "{} paint: {}",
            self.channel.label(),
            self.channel.describe(paint)
        )
    }

    pub fn open(&mut self, channel: Channel, paint: Option<CarPaint>, original: CarPaint) {
        self.channel = channel;
        self.original = original;
        self.refresh(paint);
    }
    pub fn color(&self, paint: Option<CarPaint>) -> [u8; 3] {
        self.channel
            .color(paint.unwrap_or_default())
            .or_else(|| self.channel.color(self.original))
            .unwrap_or([128; 3])
    }
    pub fn refresh(&mut self, paint: Option<CarPaint>) {
        self.hex = hex(self.color(paint));
    }
    pub fn parsed(&self) -> Option<[u8; 3]> {
        let text = self.hex.trim().strip_prefix('#').unwrap_or(self.hex.trim());
        if text.len() != 6 || !text.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        Some([
            u8::from_str_radix(&text[0..2], 16).ok()?,
            u8::from_str_radix(&text[2..4], 16).ok()?,
            u8::from_str_radix(&text[4..6], 16).ok()?,
        ])
    }
    pub fn set(&mut self, paint: &mut Option<CarPaint>, color: Option<[u8; 3]>) {
        self.update_channel(paint, color);
        self.refresh(*paint);
    }
    // Keep typed text and cursor position intact during live edits.
    pub fn update_channel(&self, paint: &mut Option<CarPaint>, color: Option<[u8; 3]>) {
        let mut updated = paint.unwrap_or_default();
        self.channel.set(&mut updated, color);
        *paint = (updated != CarPaint::default()).then_some(updated);
    }
    pub fn adjust(&mut self, paint: &mut Option<CarPaint>, component: Component, next: bool) {
        let mut color = self.color(*paint);
        let value = &mut color[component.index()];
        *value = value.saturating_add_signed(if next { 1 } else { -1 });
        self.set(paint, Some(color));
    }
}
fn hex(color: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2])
}

pub(super) fn original(car: &nfm_sim::car::CarDefinition) -> CarPaint {
    let polygons = car.model().polygons();
    CarPaint {
        primary: polygons
            .iter()
            .find(|p| p.paint == nfm_sim::model::PaintChannel::Primary)
            .map(|p| p.color),
        secondary: polygons
            .iter()
            .find(|p| p.paint == nfm_sim::model::PaintChannel::Secondary)
            .map(|p| p.color),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arbitrary_channels_edit_independently_and_restore_authored_colors() {
        let original = CarPaint {
            primary: Some([20, 30, 40]),
            secondary: Some([50, 60, 70]),
        };
        let mut editor = Editor::default();
        let mut paint = None;
        editor.open(Channel::Primary, paint, original);
        assert_eq!(editor.hex, "#141E28");
        editor.hex = "#13a79b".into();
        editor.set(&mut paint, Some(editor.parsed().unwrap()));
        editor.open(Channel::Secondary, paint, original);
        editor.hex = "c0ffee".into();
        editor.set(&mut paint, Some(editor.parsed().unwrap()));
        assert_eq!(
            paint,
            Some(CarPaint {
                primary: Some([19, 167, 155]),
                secondary: Some([192, 255, 238])
            })
        );
        editor.set(&mut paint, None);
        assert_eq!(paint.unwrap().primary, Some([19, 167, 155]));
        assert_eq!(paint.unwrap().secondary, None);
        assert_eq!(editor.color(paint), [50, 60, 70]);
        editor.open(Channel::Primary, paint, original);
        editor.set(&mut paint, None);
        assert_eq!(paint, None);
    }
    #[test]
    fn invalid_hex_is_rejected_before_byte_slicing() {
        let mut editor = Editor::default();
        for invalid in ["", "#12345", "#0000000", "#GG0000", "é1234"] {
            editor.hex = invalid.into();
            assert_eq!(editor.parsed(), None);
        }
    }
}
