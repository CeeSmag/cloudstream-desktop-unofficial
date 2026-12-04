//! Linux D-Bus wake-lock helpers for desktop session and systemd inhibitors.

use std::collections::HashMap;
use std::time::Duration;

use zbus::blocking::connection::Builder;
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedFd, OwnedObjectPath, Value};

/// Bound every D-Bus method call so an unresponsive desktop service cannot hang the worker.
const DBUS_TIMEOUT: Duration = Duration::from_secs(3);

/// GNOME SessionManager and XDG Portal flag: inhibit system suspend.
const INHIBIT_SUSPEND: u32 = 4;
/// GNOME SessionManager and XDG Portal flag: inhibit session idle (dimming, blanking, locking).
const INHIBIT_IDLE: u32 = 8;
const INHIBIT_IDLE_AND_SUSPEND: u32 = INHIBIT_SUSPEND | INHIBIT_IDLE;

/// Active D-Bus display/idle inhibitor lock. Owns the session [`Connection`] so the desktop keeps
/// the inhibitor alive until explicitly released or dropped.
pub(crate) enum DisplayDbusLock {
    ScreenSaver {
        conn: Connection,
        cookie: u32,
    },
    GnomeSession {
        conn: Connection,
        cookie: u32,
    },
    Portal {
        conn: Connection,
        request_path: OwnedObjectPath,
    },
}

impl DisplayDbusLock {
    /// True when this display inhibitor already inhibits system suspend as well.
    pub(crate) fn covers_suspend(&self) -> bool {
        matches!(self, Self::GnomeSession { .. } | Self::Portal { .. })
    }

    /// Short diagnostic name for structured logs.
    pub(crate) fn kind_name(&self) -> &'static str {
        match self {
            Self::ScreenSaver { .. } => "org.freedesktop.ScreenSaver",
            Self::GnomeSession { .. } => "org.gnome.SessionManager",
            Self::Portal { .. } => "org.freedesktop.portal.Inhibit",
        }
    }

    /// Releases the D-Bus inhibitor cleanly and drops the underlying connection.
    pub(crate) fn release(self) {
        match self {
            Self::ScreenSaver { conn, cookie } => {
                let result = conn.call_method(
                    Some("org.freedesktop.ScreenSaver"),
                    "/ScreenSaver",
                    Some("org.freedesktop.ScreenSaver"),
                    "UnInhibit",
                    &(cookie,),
                );
                log_release_error("org.freedesktop.ScreenSaver", result);
            }
            Self::GnomeSession { conn, cookie } => {
                let result = conn.call_method(
                    Some("org.gnome.SessionManager"),
                    "/org/gnome/SessionManager",
                    Some("org.gnome.SessionManager"),
                    "Uninhibit",
                    &(cookie,),
                );
                log_release_error("org.gnome.SessionManager", result);
            }
            Self::Portal { conn, request_path } => {
                let result = conn.call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    request_path.as_str(),
                    Some("org.freedesktop.portal.Request"),
                    "Close",
                    &(),
                );
                log_release_error("org.freedesktop.portal.Inhibit", result);
            }
        }
    }
}

/// Active D-Bus power/suspend inhibitor lock.
pub(crate) enum PowerDbusLock {
    PowerManagement { conn: Connection, cookie: u32 },
    Login1 { _conn: Connection, _fd: OwnedFd },
}

impl PowerDbusLock {
    /// Short diagnostic name for structured logs.
    pub(crate) fn kind_name(&self) -> &'static str {
        match self {
            Self::PowerManagement { .. } => "org.freedesktop.PowerManagement.Inhibit",
            Self::Login1 { .. } => "org.freedesktop.login1",
        }
    }

    /// Releases the power inhibitor cleanly.
    pub(crate) fn release(self) {
        match self {
            Self::PowerManagement { conn, cookie } => {
                let result = conn.call_method(
                    Some("org.freedesktop.PowerManagement.Inhibit"),
                    "/org/freedesktop/PowerManagement/Inhibit",
                    Some("org.freedesktop.PowerManagement.Inhibit"),
                    "UnInhibit",
                    &(cookie,),
                );
                log_release_error("org.freedesktop.PowerManagement.Inhibit", result);
            }
            Self::Login1 { _conn, _fd } => {
                // Dropping the file descriptor automatically releases the systemd-logind lock.
            }
        }
    }
}

/// Acquires the best available D-Bus display/idle inhibitor on the user session bus.
pub(crate) fn acquire_display(app_name: &str, reason: &str) -> Option<DisplayDbusLock> {
    let conn = open_session_bus()?;
    if let Some(cookie) = try_screensaver(&conn, app_name, reason) {
        return Some(DisplayDbusLock::ScreenSaver { conn, cookie });
    }
    if let Some(cookie) = try_gnome_session(&conn, app_name, reason) {
        return Some(DisplayDbusLock::GnomeSession { conn, cookie });
    }
    if let Some(request_path) = try_portal(&conn, reason) {
        return Some(DisplayDbusLock::Portal { conn, request_path });
    }
    None
}

/// Acquires a power/suspend inhibitor via session PowerManagement or system `systemd-logind`.
pub(crate) fn acquire_power(app_name: &str, reason: &str) -> Option<PowerDbusLock> {
    if let Some(conn) = open_session_bus() {
        if let Some(cookie) = try_power_management(&conn, app_name, reason) {
            return Some(PowerDbusLock::PowerManagement { conn, cookie });
        }
    }
    let conn = open_system_bus()?;
    let fd = try_login1(&conn, app_name, reason)?;
    Some(PowerDbusLock::Login1 {
        _conn: conn,
        _fd: fd,
    })
}

fn open_session_bus() -> Option<Connection> {
    Builder::session()
        .and_then(|builder| builder.method_timeout(DBUS_TIMEOUT).build())
        .map_err(|error| tracing::debug!(%error, "could not connect to D-Bus session bus"))
        .ok()
}

fn open_system_bus() -> Option<Connection> {
    Builder::system()
        .and_then(|builder| builder.method_timeout(DBUS_TIMEOUT).build())
        .map_err(|error| tracing::debug!(%error, "could not connect to D-Bus system bus"))
        .ok()
}

fn try_screensaver(conn: &Connection, app_name: &str, reason: &str) -> Option<u32> {
    let reply = conn
        .call_method(
            Some("org.freedesktop.ScreenSaver"),
            "/ScreenSaver",
            Some("org.freedesktop.ScreenSaver"),
            "Inhibit",
            &(app_name, reason),
        )
        .map_err(|error| tracing::debug!(%error, "org.freedesktop.ScreenSaver.Inhibit failed"))
        .ok()?;
    reply.body().deserialize::<u32>().ok()
}

fn try_gnome_session(conn: &Connection, app_name: &str, reason: &str) -> Option<u32> {
    let reply = conn
        .call_method(
            Some("org.gnome.SessionManager"),
            "/org/gnome/SessionManager",
            Some("org.gnome.SessionManager"),
            "Inhibit",
            &(app_name, 0u32, reason, INHIBIT_IDLE_AND_SUSPEND),
        )
        .map_err(|error| tracing::debug!(%error, "org.gnome.SessionManager.Inhibit failed"))
        .ok()?;
    reply.body().deserialize::<u32>().ok()
}

fn try_portal(conn: &Connection, reason: &str) -> Option<OwnedObjectPath> {
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("reason", Value::from(reason));
    let reply = conn
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Inhibit"),
            "Inhibit",
            &("", INHIBIT_IDLE_AND_SUSPEND, options),
        )
        .map_err(|error| tracing::debug!(%error, "org.freedesktop.portal.Inhibit failed"))
        .ok()?;
    reply.body().deserialize::<OwnedObjectPath>().ok()
}

fn try_power_management(conn: &Connection, app_name: &str, reason: &str) -> Option<u32> {
    let reply = conn
        .call_method(
            Some("org.freedesktop.PowerManagement.Inhibit"),
            "/org/freedesktop/PowerManagement/Inhibit",
            Some("org.freedesktop.PowerManagement.Inhibit"),
            "Inhibit",
            &(app_name, reason),
        )
        .map_err(|error| {
            tracing::debug!(%error, "org.freedesktop.PowerManagement.Inhibit failed");
        })
        .ok()?;
    reply.body().deserialize::<u32>().ok()
}

fn try_login1(conn: &Connection, app_name: &str, reason: &str) -> Option<OwnedFd> {
    let reply = conn
        .call_method(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1",
            Some("org.freedesktop.login1.Manager"),
            "Inhibit",
            &("idle:sleep", app_name, reason, "block"),
        )
        .map_err(|error| tracing::debug!(%error, "org.freedesktop.login1.Manager.Inhibit failed"))
        .ok()?;
    reply.body().deserialize::<OwnedFd>().ok()
}

fn log_release_error(service: &str, result: zbus::Result<zbus::Message>) {
    if let Err(error) = result {
        tracing::debug!(service, %error, "D-Bus uninhibit returned an error; dropping connection");
    }
}
