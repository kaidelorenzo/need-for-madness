//! Native clipboard bound to the application window; memory-only in headless tests.
use bevy::{prelude::*, window::PrimaryWindow, winit::WinitWindows};

#[derive(Default)]
pub(crate) struct Clipboard {
    native: Option<nfm_clipboard::Clipboard>,
    error: Option<String>,
    text: String,
    attempted: bool,
}
impl Clipboard {
    pub fn read(&self) -> Result<String, String> {
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        self.native
            .as_ref()
            .map_or_else(|| Ok(self.text.clone()), nfm_clipboard::Clipboard::read)
    }
    pub fn set_text(&mut self, text: String) -> Result<(), String> {
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        if let Some(native) = &mut self.native {
            native.write(text)?;
        } else {
            self.text = text;
        }
        Ok(())
    }
}
pub(crate) fn install(app: &mut App) {
    app.insert_non_send(Clipboard::default())
        .add_systems(PreUpdate, connect);
}
#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy system parameters are passed by value"
)]
fn connect(
    mut clipboard: NonSendMut<Clipboard>,
    windows: Option<NonSend<WinitWindows>>,
    primary: Query<Entity, With<PrimaryWindow>>,
) {
    if clipboard.attempted {
        return;
    }
    let Some(window) = windows.as_ref().and_then(|windows| {
        primary
            .single()
            .ok()
            .and_then(|entity| windows.get_window(entity))
    }) else {
        return;
    };
    clipboard.attempted = true;
    match nfm_clipboard::Clipboard::connect(window) {
        Ok(native) => clipboard.native = Some(native),
        Err(error) => clipboard.error = Some(format!("Clipboard unavailable: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::Clipboard;
    #[test]
    fn clipboard_errors_are_reported_instead_of_using_the_headless_buffer() {
        let mut clipboard = Clipboard {
            error: Some("native clipboard unavailable".into()),
            ..Clipboard::default()
        };
        assert_eq!(
            clipboard.read().unwrap_err(),
            "native clipboard unavailable"
        );
        assert_eq!(
            clipboard.set_text("room key".into()).unwrap_err(),
            "native clipboard unavailable"
        );
        assert_eq!(clipboard.text, "");
    }
}
