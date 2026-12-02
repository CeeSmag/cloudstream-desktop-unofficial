//! Pure data types for live plugin settings UI sessions (`openSettings` rendered offscreen).

/// Which UI runtime a plugin's `openSettings(context)` produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsUiMode {
    /// Plugin built a Jetpack Compose `ComposeView` dialog.
    Compose,
    /// Plugin built an Android View / `AlertDialog` / `DialogFragment` tree.
    Views,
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
}

impl Default for SettingsUiOpenSpec {
    fn default() -> Self {
        Self {
            width: 520,
            height: 740,
            scale: 1.0,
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
    /// Back navigation / Escape.
    Back,
    /// Viewport resized or display scale changed.
    Resize(SettingsUiOpenSpec),
}

/// Decoded RGBA8888 frame ready to display in the desktop UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsUiFrame {
    /// Physical frame width in pixels.
    pub width: u32,
    /// Physical frame height in pixels.
    pub height: u32,
    /// Straight RGBA8888 pixel buffer (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
}

/// State snapshot returned by the sidecar after open, input, poll, or close.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettingsUiUpdate {
    /// Opaque session identifier allocated by the sidecar.
    pub session_id: String,
    /// Active UI mode (`Compose`, `Views`, or `None`).
    pub mode: SettingsUiMode,
    /// `true` while the plugin dialog remains open.
    pub open: bool,
    /// `true` if the plugin wrote or removed any preference during this session.
    pub dirty: bool,
    /// `true` when Compose still has pending animations/invalidations to poll.
    pub has_more_frames: bool,
    /// Newly rendered frame when pixels changed.
    pub frame: Option<SettingsUiFrame>,
    /// Transient toast message emitted by the plugin, if any.
    pub toast: Option<String>,
    /// External URL requested by the plugin (`Intent` / `WebView`) for user confirmation.
    pub external_url: Option<String>,
}
