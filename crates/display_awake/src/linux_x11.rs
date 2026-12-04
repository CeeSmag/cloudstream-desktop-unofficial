//! X11 MIT-SCREEN-SAVER fallback when no Linux desktop D-Bus display inhibitor is available.

use x11rb::connection::Connection as _;
use x11rb::errors::ReplyError;
use x11rb::protocol::screensaver::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

/// Holds an X11 connection with MIT-SCREEN-SAVER suspended (`screensaver_suspend(1)`).
pub(crate) struct X11ScreensaverLock {
    conn: RustConnection,
}

impl X11ScreensaverLock {
    /// Connects to `$DISPLAY` and suspends the X11 screensaver / DPMS if supported.
    pub(crate) fn acquire() -> Option<Self> {
        std::env::var_os("DISPLAY")?;
        let (conn, _screen) = x11rb::connect(None)
            .map_err(|error| tracing::debug!(%error, "X11 screensaver fallback could not connect"))
            .ok()?;
        conn.screensaver_query_version(1, 1)
            .map_err(ReplyError::from)
            .and_then(|cookie| cookie.reply())
            .map_err(|error| tracing::debug!(%error, "X11 MIT-SCREEN-SAVER extension unavailable"))
            .ok()?;
        conn.screensaver_suspend(1)
            .map_err(ReplyError::from)
            .and_then(|cookie| cookie.check())
            .map_err(|error| tracing::debug!(%error, "X11 screensaver_suspend(1) failed"))
            .ok()?;
        Some(Self { conn })
    }

    /// Re-enables the X11 screensaver and closes the connection.
    pub(crate) fn release(self) {
        if let Err(error) = self
            .conn
            .screensaver_suspend(0)
            .and_then(|_| self.conn.flush())
        {
            tracing::debug!(%error, "X11 screensaver_suspend(0) failed; dropping connection");
        }
    }
}
