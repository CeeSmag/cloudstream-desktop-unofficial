//! `cloudstream-verify`: the Cloudflare verification helper started by CloudStream.
//!
//! Usage: `cloudstream-verify --exchange <dir> [--trusted-exchange <dir>] --profile <dir>
//! [--max-windows <n>]`. It reads commands on stdin (`cloudflare_bridge::HelperCommand`), prints statuses on stdout, and exits
//! when stdin closes.
//!
//! Second use, on Windows: `cloudstream-verify --pages --profile <dir> --plugin <name> --owner
//! <window> [--debug]` shows the web pages of a plugin's settings (`pages`).
#![deny(unsafe_code)]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod browser_cookies;
mod browser_view;
mod card_desk;
mod check_course;
#[cfg(all(windows, feature = "check-lab"))]
mod check_lab;
mod check_log;
mod check_stage;
mod check_story;
mod check_window;
mod context_reaper;
mod context_slimming;
mod helper_app;
mod helper_events;
mod input_threads;
mod log_switch;
mod outbox;
mod page_fetches;
// Only WebView2 sends the reports it reads; the rules are tested on every system.
#[cfg_attr(not(windows), allow(dead_code))]
mod page_notes;
mod page_resolve;
#[cfg(windows)]
mod pages;
#[cfg(target_os = "linux")]
mod picture_input;
// Only Linux draws the page for the app; the rules are tested on every system.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod picture_pixels;
#[cfg(target_os = "linux")]
mod picture_window;
mod resolve_manager;
mod resolve_view;
mod site_window;
mod system_routes;
mod verification;
mod viewer_need;
mod waiters;
#[cfg(target_os = "linux")]
mod webkit_environment;
#[cfg(windows)]
mod webview2_environment;
mod window_place;
#[cfg(windows)]
mod windows_presentation;

use std::path::PathBuf;
use std::process::ExitCode;

use cloudflare_bridge::ExchangeFolders;

fn main() -> ExitCode {
    let args = || std::env::args().skip(1);
    let is_debug = args().any(|arg| arg == "--debug");
    let Some(log) = log_switch::LogSwitch::install(is_debug) else {
        return ExitCode::FAILURE;
    };
    #[cfg(all(windows, feature = "check-lab"))]
    if !check_lab::announce() {
        return ExitCode::FAILURE;
    }
    #[cfg(windows)]
    if let Some(config) = parse_pages_args(args()) {
        pages::run(config);
    }
    match parse_args(args()) {
        Some((config, _)) => {
            #[cfg(target_os = "linux")]
            webkit_environment::apply_gpu_env();
            helper_app::run(config, log)
        }
        None => {
            tracing::error!("usage: cloudstream-verify --exchange <dir> --profile <dir> [--max-windows <n>] [--debug]");
            ExitCode::FAILURE
        }
    }
}

/// The arguments of the page browser; `None` for those of the verification helper.
#[cfg(windows)]
fn parse_pages_args(args: impl Iterator<Item = String>) -> Option<pages::PagesConfig> {
    let mut args = args.skip_while(|arg| arg != "--pages").skip(1);
    let (mut folder, mut profile, mut owner) = (None, None, None);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--profile" => folder = args.next().map(PathBuf::from),
            "--plugin" => profile = args.next(),
            "--owner" => owner = args.next()?.parse().ok(),
            _ => {}
        }
    }
    Some(pages::PagesConfig {
        folder: folder?,
        profile: profile?,
        owner: owner?,
    })
}

fn parse_args(args: impl Iterator<Item = String>) -> Option<(helper_app::HelperConfig, bool)> {
    let (mut exchange, mut trusted, mut profile) = (None, None, None);
    let (mut resolve_profiles, mut debug, mut max_windows) = (None, false, None);
    let mut args = args;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--exchange" => exchange = args.next().map(PathBuf::from),
            "--trusted-exchange" => trusted = args.next().map(PathBuf::from),
            "--profile" => profile = args.next().map(PathBuf::from),
            "--resolve-profiles" => resolve_profiles = args.next().map(PathBuf::from),
            "--debug" => debug = true,
            "--max-windows" => max_windows = Some(args.next()?.parse().ok()?),
            _ => return None,
        }
    }
    let profile = profile?;
    let resolve_profiles = resolve_profiles.unwrap_or_else(|| default_resolve_profiles(&profile));
    Some((
        helper_app::HelperConfig {
            exchange: ExchangeFolders::new(exchange?, trusted),
            profile,
            resolve_profiles,
            max_windows: max_windows.unwrap_or(helper_app::DEFAULT_MAX_WINDOWS),
        },
        debug,
    ))
}

fn default_resolve_profiles(profile: &std::path::Path) -> PathBuf {
    profile
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(profile)
        .join("webview_resolver")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Option<(helper_app::HelperConfig, bool)> {
        parse_args(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn parse_args_reads_the_window_limit() {
        let (config, _) = parse(&["--exchange", "e", "--profile", "p", "--max-windows", "2"])
            .expect("valid arguments");
        assert_eq!(config.max_windows, 2);
    }

    #[test]
    fn parse_args_reads_where_trusted_plugins_ask() {
        let folder = PathBuf::from;
        let (config, _) = parse(&[
            "--exchange",
            "e",
            "--trusted-exchange",
            "t",
            "--profile",
            "p",
        ])
        .expect("valid arguments");
        assert_eq!(
            config.exchange,
            ExchangeFolders::new(folder("e"), Some(folder("t")))
        );
        let (config, _) = parse(&["--exchange", "e", "--profile", "p"]).expect("valid");
        assert_eq!(config.exchange, folder("e").into());
    }

    #[test]
    fn parse_args_without_a_window_limit_uses_the_default() {
        let (config, _) = parse(&["--exchange", "e", "--profile", "p"]).expect("valid");
        assert_eq!(config.max_windows, helper_app::DEFAULT_MAX_WINDOWS);
    }

    #[test]
    fn parse_args_refuses_a_window_limit_that_is_not_a_number() {
        assert!(parse(&["--exchange", "e", "--profile", "p", "--max-windows", "lots"]).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn the_page_browser_has_arguments_of_its_own() {
        let parse = |args: &[&str]| parse_pages_args(args.iter().map(|arg| (*arg).to_owned()));
        let config = parse(&[
            "--pages",
            "--profile",
            "f",
            "--plugin",
            "p",
            "--owner",
            "77",
        ])
        .expect("valid arguments");
        assert_eq!(config.folder, PathBuf::from("f"));
        assert_eq!((config.profile.as_str(), config.owner), ("p", 77));
        assert!(parse(&["--exchange", "e", "--profile", "p"]).is_none());
        assert!(parse(&["--pages", "--profile", "f", "--plugin", "p", "--owner", "x"]).is_none());
    }

    #[test]
    fn parse_args_reads_or_defaults_resolve_profiles() {
        let (explicit, _) = parse(&[
            "--exchange",
            "e",
            "--profile",
            "/d/cloudflare_browser",
            "--resolve-profiles",
            "/d/custom_resolver",
        ])
        .expect("valid");
        assert_eq!(
            explicit.resolve_profiles,
            PathBuf::from("/d/custom_resolver")
        );
        let (derived, _) =
            parse(&["--exchange", "e", "--profile", "/d/cloudflare_browser"]).expect("valid");
        assert_eq!(
            derived.resolve_profiles,
            PathBuf::from("/d/webview_resolver")
        );
    }
}
