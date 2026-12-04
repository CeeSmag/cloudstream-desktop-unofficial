//! Linux wake-lock backend combining D-Bus desktop/systemd inhibitors with an X11 fallback.

use crate::linux_dbus::{self, DisplayDbusLock, PowerDbusLock};
use crate::linux_x11::X11ScreensaverLock;
use crate::worker::AwakeBackend;

enum DisplayLock {
    Dbus(DisplayDbusLock),
    X11(Box<X11ScreensaverLock>),
}

impl DisplayLock {
    fn covers_suspend(&self) -> bool {
        match self {
            Self::Dbus(lock) => lock.covers_suspend(),
            Self::X11(_) => false,
        }
    }

    fn kind_name(&self) -> &'static str {
        match self {
            Self::Dbus(lock) => lock.kind_name(),
            Self::X11(_) => "x11-screensaver",
        }
    }

    fn release(self) {
        match self {
            Self::Dbus(lock) => lock.release(),
            Self::X11(lock) => lock.release(),
        }
    }
}

/// Active Linux wake locks kept alive until playback pauses, stops, or exits.
pub(crate) struct LinuxGuard {
    display: Option<DisplayLock>,
    power: Option<PowerDbusLock>,
}

/// Linux display and power inhibitor backend.
pub(crate) struct LinuxBackend {
    app_name: &'static str,
    reason: &'static str,
}

impl LinuxBackend {
    pub(crate) fn new(app_name: &'static str, reason: &'static str) -> Self {
        Self { app_name, reason }
    }
}

impl AwakeBackend for LinuxBackend {
    type Guard = LinuxGuard;

    fn acquire(&mut self) -> Option<Self::Guard> {
        let display = linux_dbus::acquire_display(self.app_name, self.reason)
            .map(DisplayLock::Dbus)
            .or_else(|| X11ScreensaverLock::acquire().map(|lock| DisplayLock::X11(Box::new(lock))));
        let power = if display.as_ref().is_some_and(DisplayLock::covers_suspend) {
            None
        } else {
            linux_dbus::acquire_power(self.app_name, self.reason)
        };
        if display.is_none() && power.is_none() {
            tracing::debug!("no Linux display or power inhibitor backend was available");
            return None;
        }
        let display_backend = display.as_ref().map_or("none", DisplayLock::kind_name);
        let power_backend = power
            .as_ref()
            .map_or("covered-or-none", PowerDbusLock::kind_name);
        tracing::debug!(
            display_backend,
            power_backend,
            "linux display and system wake lock acquired"
        );
        Some(LinuxGuard { display, power })
    }

    fn release(&mut self, guard: Self::Guard) {
        if let Some(display) = guard.display {
            display.release();
        }
        if let Some(power) = guard.power {
            power.release();
        }
        tracing::debug!("linux display and system wake lock released");
    }
}
