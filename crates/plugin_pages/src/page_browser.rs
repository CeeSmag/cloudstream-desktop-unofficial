//! Starts the page browser when a plugin first needs it and talks to it.
//!
//! One thread owns the program and writes the orders to it, another one reads what it says, so that
//! neither the app's window nor the plugin's thread ever waits for it.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use core_model::{PageCommand, PageEvent};

use crate::page_order::{read_event, write_order, PageOrder};

/// How long the program may take to close its pages by itself.
const GOODBYE: Duration = Duration::from_secs(2);
const LOOK: Duration = Duration::from_millis(20);

/// The program that shows web pages, and where it keeps what they store.
#[derive(Debug, Clone)]
pub struct PageProgram {
    /// The program.
    pub program: PathBuf,
    /// Where the browser keeps things. Every plugin has a folder of its own in it.
    pub folder: PathBuf,
}

impl PageProgram {
    /// How to start it for a plugin's file, on top of the window `owner` of the app.
    pub fn launch(&self, plugin_file: &str, owner: isize) -> PageLaunch {
        let args = [
            "--pages",
            "--profile",
            &self.folder.to_string_lossy(),
            "--plugin",
            &profile_name(plugin_file),
            "--owner",
            &owner.to_string(),
        ];
        PageLaunch {
            program: self.program.clone(),
            args: args.map(str::to_owned).to_vec(),
        }
    }

    /// Deletes the sign-ins and everything else that the pages of a removed plugin stored.
    pub fn forget(&self, plugin_file: &str) -> std::io::Result<()> {
        // The second one is of versions in which all plugins shared one folder.
        for shared in [None, Some("EBWebView")] {
            let folder = shared.map_or_else(|| self.folder.clone(), |it| self.folder.join(it));
            match std::fs::remove_dir_all(folder.join(profile_name(plugin_file))) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }
}

/// The name of a plugin's folder and profile, which may not have every character of a file name.
fn profile_name(plugin_file: &str) -> String {
    format!("plugin-{}", core_model::stable_key(plugin_file))
}

/// How to start the page browser.
#[derive(Debug, Clone)]
pub struct PageLaunch {
    /// The program.
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<String>,
}

enum Message {
    Order(PageOrder),
    Quit,
}

/// Brings orders to a [`PageBrowser`]; one may be kept wherever orders come from.
#[derive(Clone)]
pub struct PageOrders(Sender<Message>);

impl PageOrders {
    /// Brings one order. Orders arrive in the order they were given in; after the browser is gone
    /// they do nothing.
    pub fn give(&self, order: PageOrder) {
        let _ = self.0.send(Message::Order(order));
    }
}

/// The browser of one visit to a plugin's settings. Letting go of it closes every page.
pub struct PageBrowser {
    orders: PageOrders,
    events: Receiver<PageEvent>,
}

impl PageBrowser {
    /// Nothing starts until the plugin needs a browser. Without a `launch` every page fails.
    pub fn new(launch: Option<PageLaunch>) -> Self {
        let (orders, waiting) = mpsc::channel();
        let (events_tx, events) = mpsc::channel();
        let desk = Desk {
            launch,
            events: events_tx,
            running: None,
        };
        let started = thread::Builder::new()
            .name("plugin-pages".into())
            .spawn(move || desk.serve(&waiting));
        if let Err(error) = started {
            tracing::error!(%error, "could not start the thread of the page browser");
        }
        Self {
            orders: PageOrders(orders),
            events,
        }
    }

    /// For giving orders from elsewhere.
    pub fn orders(&self) -> PageOrders {
        self.orders.clone()
    }

    /// What happened in the pages since the last call.
    pub fn events(&self) -> Vec<PageEvent> {
        self.events.try_iter().collect()
    }
}

impl Drop for PageBrowser {
    fn drop(&mut self) {
        // The app's window may still keep a copy of `orders`, so the end of the channel is not enough.
        let _ = self.orders.0.send(Message::Quit);
    }
}

struct Running {
    child: Child,
    stdin: ChildStdin,
}

/// The thread that owns the program.
struct Desk {
    launch: Option<PageLaunch>,
    events: Sender<PageEvent>,
    running: Option<Running>,
}

impl Desk {
    fn serve(mut self, waiting: &Receiver<Message>) {
        while let Ok(Message::Order(order)) = waiting.recv() {
            self.carry_out(&order);
        }
        if let Some(running) = self.running.take() {
            say_goodbye(running);
        }
    }

    fn carry_out(&mut self, order: &PageOrder) {
        if self.running.is_none() {
            if !starts_the_browser(order) {
                return;
            }
            match self.start() {
                Ok(running) => self.running = Some(running),
                Err(error) => {
                    tracing::warn!(%error, "the page browser did not start");
                    return self.fail("Web pages cannot be shown here");
                }
            }
        }
        if let Err(error) = self.write(order) {
            tracing::warn!(%error, "the page browser no longer listens");
            if let Some(gone) = self.running.take() {
                say_goodbye(gone);
            }
            self.fail("The web page closed unexpectedly");
        }
    }

    fn write(&mut self, order: &PageOrder) -> std::io::Result<()> {
        let Some(running) = self.running.as_mut() else {
            return Ok(());
        };
        running.stdin.write_all(write_order(order)?.as_bytes())?;
        running.stdin.flush()
    }

    fn fail(&self, reason: &str) {
        let reason = reason.to_owned();
        let _ = self.events.send(PageEvent::Failed { page: None, reason });
    }

    fn start(&self) -> std::io::Result<Running> {
        let missing = |what| std::io::Error::new(std::io::ErrorKind::NotFound, what);
        let launch = self.launch.as_ref();
        let launch = launch.ok_or_else(|| missing("there is no page browser on this system"))?;
        let mut command = Command::new(&launch.program);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .args(&launch.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let stdin = child.stdin.take().ok_or_else(|| missing("no input"))?;
        let stdout = child.stdout.take().ok_or_else(|| missing("no output"))?;
        let events = self.events.clone();
        thread::Builder::new()
            .name("plugin-pages-out".into())
            .spawn(move || forward(stdout, &events))?;
        tracing::info!(pid = child.id(), "page browser started");
        Ok(Running { child, stdin })
    }
}

/// Whether an order has to reach a browser that is not there yet; the others are about pages, of
/// which there are none.
fn starts_the_browser(order: &PageOrder) -> bool {
    let PageOrder::Plugin(command) = order else {
        return false;
    };
    match command {
        PageCommand::Load { .. }
        | PageCommand::ShowHtml { .. }
        // Given before the first page is loaded, which shall find it.
        | PageCommand::Expose { .. }
        | PageCommand::SetCookie { .. }
        | PageCommand::ClearCookies { .. }
        | PageCommand::ClearStorage => true,
        PageCommand::Evaluate { .. } | PageCommand::Act { .. } | PageCommand::Close { .. } => false,
    }
}

/// The program closes its pages when its input ends; one that does not is ended.
fn say_goodbye(running: Running) {
    let Running { mut child, stdin } = running;
    drop(stdin);
    let until = Instant::now() + GOODBYE;
    while Instant::now() < until {
        match child.try_wait() {
            Ok(None) => thread::sleep(LOOK),
            Ok(Some(_)) | Err(_) => return,
        }
    }
    tracing::warn!("the page browser did not close by itself");
    if let Err(error) = child.kill() {
        tracing::debug!(%error, "the page browser had already ended");
    }
    let _ = child.wait();
}

fn forward(stdout: ChildStdout, events: &Sender<PageEvent>) {
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else {
            break;
        };
        let event = match read_event(&line) {
            Some(Ok(event)) => event,
            Some(Err(error)) => {
                tracing::warn!(%error, "the page browser sent something unreadable");
                continue;
            }
            None => {
                tracing::debug!(%line, "page browser");
                continue;
            }
        };
        if events.send(event).is_err() {
            return;
        }
    }
    let reason = "The web page closed unexpectedly".to_owned();
    // Nobody listens any more when the settings were closed, which is the usual end.
    let _ = events.send(PageEvent::Failed { page: None, reason });
}

#[cfg(test)]
#[path = "page_browser_tests.rs"]
mod tests;
