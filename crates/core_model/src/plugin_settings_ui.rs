//! Pure data types for live plugin settings UI sessions (`openSettings` rendered offscreen).

use crate::{PageCommand, PageEvent, PageView};

/// Which UI runtime a plugin's `openSettings(context)` produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsUiMode {
    /// Plugin built a Jetpack Compose `ComposeView` dialog.
    Compose,
    /// Plugin built an Android View / `AlertDialog` / `DialogFragment` tree.
    Views,
    /// The plugin shows nothing now but may do so any moment: it is still opening its first window,
    /// or closed one and is about to open the next.
    Waiting,
    /// Plugin has no `openSettings` or produced no dialog; fall back to the preference form.
    #[default]
    None,
}

/// Logical surface size and display scale requested by the desktop UI.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettingsUiOpenSpec {
    /// Logical width in density-independent pixels.
    pub width: u32,
    /// Logical height in density-independent pixels.
    pub height: u32,
    /// Display HiDPI scale factor (clamped in the sidecar to `1.0..=2.0`).
    pub scale: f32,
    /// Whether the app has a browser for the plugin's web pages. Without one the viewer is asked to
    /// open them in their own.
    pub shows_pages: bool,
}

impl Default for SettingsUiOpenSpec {
    fn default() -> Self {
        Self {
            width: 520,
            height: 740,
            scale: 1.0,
            shows_pages: false,
        }
    }
}

/// Modifier key state attached to keyboard events sent to the settings surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SettingsUiKeyModifiers {
    /// Control key held.
    pub ctrl: bool,
    /// Shift key held.
    pub shift: bool,
    /// Alt key held.
    pub alt: bool,
    /// Meta / Super / Command key held.
    pub meta: bool,
}

/// One user interaction forwarded from the desktop surface to the plugin settings scene.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingsUiInput {
    /// Primary mouse button pressed at logical `(x, y)`.
    PointerDown {
        /// Logical X coordinate inside the surface.
        x: f32,
        /// Logical Y coordinate inside the surface.
        y: f32,
    },
    /// Mouse moved to logical `(x, y)`.
    PointerMove {
        /// Logical X coordinate inside the surface.
        x: f32,
        /// Logical Y coordinate inside the surface.
        y: f32,
    },
    /// Primary mouse button released at logical `(x, y)`.
    PointerUp {
        /// Logical X coordinate inside the surface.
        x: f32,
        /// Logical Y coordinate inside the surface.
        y: f32,
    },
    /// Scroll wheel delta at logical `(x, y)`.
    Scroll {
        /// Logical X coordinate inside the surface.
        x: f32,
        /// Logical Y coordinate inside the surface.
        y: f32,
        /// Horizontal scroll delta in lines/steps.
        delta_x: f32,
        /// Vertical scroll delta in lines/steps.
        delta_y: f32,
    },
    /// Key pressed down.
    KeyDown {
        /// Canonical key name (`backspace`, `enter`, `escape`, `left`, ...).
        key: String,
        /// Optional UTF-8 character text produced by the key.
        text: String,
        /// Active keyboard modifiers.
        modifiers: SettingsUiKeyModifiers,
    },
    /// Key released.
    KeyUp {
        /// Canonical key name.
        key: String,
        /// Optional UTF-8 character text.
        text: String,
        /// Active keyboard modifiers.
        modifiers: SettingsUiKeyModifiers,
    },
    /// Committed text typed by the user.
    Text(String),
    /// Explicit host-initiated clipboard paste (never read silently by the plugin).
    Paste(String),
    /// The viewer's clipboard, handed over because the plugin asked for it
    /// ([`SettingsUiUpdate::wants_clipboard`]); the button that asked is pressed again.
    Clipboard(String),
    /// Back navigation / Escape.
    Back,
    /// Viewport resized or display scale changed.
    Resize(SettingsUiOpenSpec),
    /// What happened in the plugin's web pages.
    Pages(Vec<PageEvent>),
}

/// The phone screen the plugin's windows are on, which is mostly see-through.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SettingsUiScreen {
    /// Width in pixels; 0 while there is no window.
    pub width: u32,
    /// Height in pixels; 0 while there is no window.
    pub height: u32,
    /// How many of its pixels make one logical pixel of the app's window.
    pub scale: f32,
    /// How dark everything around the plugin's windows is, 0 to 1.
    pub backdrop: f32,
}

/// Decoded RGBA8888 frame ready to display in the desktop UI: the part of the screen with windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsUiFrame {
    /// Where its left edge is on the screen, in pixels.
    pub x: u32,
    /// Where its top edge is on the screen, in pixels.
    pub y: u32,
    /// Physical frame width in pixels.
    pub width: u32,
    /// Physical frame height in pixels.
    pub height: u32,
    /// Straight RGBA8888 pixel buffer (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
}

/// State snapshot returned by the sidecar after open, input, poll, or close.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SettingsUiUpdate {
    /// Opaque session identifier allocated by the sidecar.
    pub session_id: String,
    /// Which UI runtime shows something, or that nothing is shown (yet).
    pub mode: SettingsUiMode,
    /// `true` while the plugin dialog remains open.
    pub open: bool,
    /// `true` if the plugin wrote or removed any preference during this session.
    pub dirty: bool,
    /// `true` when Compose still has pending animations/invalidations to poll.
    pub has_more_frames: bool,
    /// The screen the frame is on.
    pub screen: SettingsUiScreen,
    /// Newly rendered frame when pixels changed.
    pub frame: Option<SettingsUiFrame>,
    /// Transient toast message emitted by the plugin, if any.
    pub toast: Option<String>,
    /// External URL requested by the plugin (`Intent` / `WebView`) for user confirmation.
    pub external_url: Option<String>,
    /// Text the plugin copied, for the viewer's own clipboard.
    pub copied: Option<String>,
    /// After a click the plugin looked for text on the clipboard; only the viewer can hand it over.
    pub wants_clipboard: bool,
    /// The plugin asked for the app to start again, which here means loading the plugin anew.
    pub restart: bool,
    /// What the browser of the plugin's web pages is to do, in this order.
    pub pages: Vec<PageCommand>,
    /// Where one of these pages is to be seen, if one is.
    pub page_view: Option<PageView>,
}
