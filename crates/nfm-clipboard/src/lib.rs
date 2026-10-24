//! Window-bound system clipboard, including GNOME's `wl_data_device` protocol.
//! Native display access stays on the creating thread; the retained Bevy handle
//! keeps its window/display alive until after the clipboard has been dropped.
use bevy_window::{RawHandleWrapper, ThreadLockedRawWindowHandleWrapper, WindowWrapper};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

/// A native clipboard with an owned display lifetime. Intentionally neither `Send` nor `Sync`.
///
/// ```compile_fail
/// fn require_send<T: Send>() {}
/// require_send::<nfm_clipboard::Clipboard>();
/// ```
/// ```compile_fail
/// fn require_sync<T: Sync>() {}
/// require_sync::<nfm_clipboard::Clipboard>();
/// ```
pub struct Clipboard {
    // Rust drops fields in declaration order: native clipboard before display.
    native: window_clipboard::Clipboard,
    _display: ThreadLockedRawWindowHandleWrapper,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
impl Clipboard {
    /// Connect on the window's event-loop thread.
    ///
    /// # Errors
    /// Returns an error if the window handle or native clipboard is unavailable.
    #[allow(
        unsafe_code,
        reason = "owns the window/display until native clipboard destruction"
    )]
    pub fn connect<W: HasWindowHandle + HasDisplayHandle + 'static>(
        window: &WindowWrapper<W>,
    ) -> Result<Self, String> {
        // Obtain handles from the actual window here, so the platform checks
        // their availability on this thread before producing the locked owner.
        let owner = RawHandleWrapper::new(window).map_err(|e| e.to_string())?;
        // SAFETY: the handles were obtained on this thread, and the returned
        // owner remains inside this !Send/!Sync clipboard for its entire lifetime.
        let display = unsafe { owner.get_handle() };
        // SAFETY: `display` owns a strong reference to the window and outlives
        // `native`, including at drop. Neither can leave the creating thread.
        let native =
            unsafe { window_clipboard::Clipboard::connect(&display) }.map_err(|e| e.to_string())?;
        Ok(Self {
            native,
            _display: display,
            _thread: std::marker::PhantomData,
        })
    }
    /// # Errors
    /// Returns the native error if text cannot be read.
    pub fn read(&self) -> Result<String, String> {
        self.native.read().map_err(|e| e.to_string())
    }
    /// # Errors
    /// Returns the native error if text cannot be written.
    pub fn write(&mut self, text: String) -> Result<(), String> {
        self.native.write(text).map_err(|e| e.to_string())
    }
}
