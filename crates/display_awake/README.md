# display_awake

Prevents OS screen dimming, display blanking, screensaver activation, and idle sleep while video
playback is active, without blocking the UI thread.

## Public API

- `DisplayAwake::start(app_name, reason)` — spawns a dedicated background thread for OS wake locks.
- `DisplayAwake::set_active(bool)` — non-blocking, coalescing toggle; safe to call from any thread.
- `Drop` — signals shutdown, releases any active OS lock, and joins the worker thread.

## Platform backends

- **Windows**: `SetThreadExecutionState` (`ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED`)
  executed exclusively on the dedicated worker thread (localized `unsafe` in `windows_backend.rs`).
- **Linux**: pure-safe D-Bus (`org.freedesktop.ScreenSaver` → `org.gnome.SessionManager` →
  `org.freedesktop.portal.Inhibit`, plus `org.freedesktop.PowerManagement.Inhibit` →
  `org.freedesktop.login1` when suspend is not already covered) with an `x11rb` MIT-SCREEN-SAVER
  fallback when no D-Bus display inhibitor is available.

## Testing

```bash
cargo test -p display_awake
```
