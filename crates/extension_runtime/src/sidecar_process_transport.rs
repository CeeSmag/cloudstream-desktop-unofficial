use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use extension_api::GatewayError;
use serde_json::{json, Value};

use crate::call_timeouts::ALIVE_CHECK_TIMEOUT;
use crate::plugin_homes::HomeLease;
use crate::reply_router::ReplyRouter;
use crate::reply_wait::{await_reply, DeadlineHold, PendingCall};
use crate::rpc_message::{
    encode_request, is_per_process_method, missing_sidecar_error, same_extension_load,
};
use crate::sidecar_process_kill::{discard_running, take_if_exited};
use crate::sidecar_process_start::{start_sidecar, RunningSidecar};
use crate::{RpcTransport, SidecarLaunchConfig};

/// Error type the sidecar answers when every one of its call threads and waiting places is taken.
const BUSY_ERROR: &str = "Busy";

/// The sidecar method that gives up a call in progress: `{"id": <that call's id>}`.
const CANCEL_METHOD: &str = "cancel_call";

/// `RpcTransport` that talks JSON lines to a child process.
///
/// Several calls share the child at once: each request carries an id, the child answers in the
/// order calls finish, and a reader thread hands each reply to its call (`ReplyRouter`). The
/// lock is held only to start the child and write a request, never while a call waits.
///
/// The child is started on first use. When a call times out it is cancelled in the child, and the
/// child is restarted only if it then fails to answer `ping` too, so one slow plugin call no longer
/// ends the plugin's other calls. A child that exits is started again by the next call.
pub struct SidecarProcessTransport {
    config: SidecarLaunchConfig,
    running: Mutex<Option<RunningSidecar>>,
    next_request_id: AtomicU64,
    /// Keeps calls in flight from timing out while a verification window is open.
    hold: DeadlineHold,
    /// Calls repeated on every fresh start, for example loading the installed extensions.
    startup_calls: Mutex<Vec<StartupCall>>,
    /// Process id of the running sidecar (0 when none), readable without the lock.
    pid: AtomicU32,
    /// Set when the app is closing: no sidecar is started any more.
    closed: AtomicBool,
    /// Counts the sidecars started (changed only under the lock). A call remembers the one it was
    /// sent to, so a late failure never discards a sidecar started after it.
    generation: AtomicU64,
    alive_check_timeout: Duration,
    /// Keeps the plugin's stored data in the sidecar's folder as long as a sidecar may run.
    home: Option<HomeLease>,
}

/// A call to repeat whenever a fresh sidecar is started.
struct StartupCall {
    method: String,
    params: Value,
    timeout: Duration,
}

/// Method, params, and deadline for one call.
struct CallRequest<'a> {
    method: &'a str,
    params: &'a Value,
    timeout: Duration,
}

/// A request written to a sidecar, waiting for its reply.
struct SentCall {
    id: u64,
    generation: u64,
    router: Arc<ReplyRouter>,
    reply: Receiver<String>,
}

/// Which sidecar a request may go to.
#[derive(Clone, Copy)]
enum Target {
    /// The running one, started first if there is none.
    Any,
    /// Only the sidecar of this generation, if it still runs.
    Started(u64),
}

impl SidecarProcessTransport {
    /// Creates a transport; nothing is started until the first call.
    pub fn new(config: SidecarLaunchConfig) -> Self {
        Self {
            config,
            running: Mutex::new(None),
            next_request_id: AtomicU64::new(1),
            hold: DeadlineHold::default(),
            startup_calls: Mutex::new(Vec::new()),
            pid: AtomicU32::new(0),
            closed: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            alive_check_timeout: ALIVE_CHECK_TIMEOUT,
            home: None,
        }
    }

    /// Holds `home` until `shutdown`, after which no sidecar of this transport runs any more.
    #[must_use]
    pub(crate) fn holding(mut self, home: HomeLease) -> Self {
        self.home = Some(home);
        self
    }

    /// How long the sidecar has to answer `ping` after a call timed out before it is restarted
    /// (default `ALIVE_CHECK_TIMEOUT`).
    #[must_use]
    pub fn with_alive_check_timeout(mut self, timeout: Duration) -> Self {
        self.alive_check_timeout = timeout;
        self
    }

    fn lock_running(&self) -> MutexGuard<'_, Option<RunningSidecar>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sends one request and waits for its reply, then deals with what a failure says about the
    /// sidecar (see `after_failure`).
    fn attempt(&self, request: &CallRequest<'_>) -> Result<Value, GatewayError> {
        let sent = self.send(request, Target::Any)?;
        let outcome = self.wait(&sent, request);
        if let Err(error) = &outcome {
            self.after_failure(&sent, request.method, error);
        }
        outcome
    }

    /// Writes the request under the lock, starting the sidecar first when `target` allows it.
    fn send(&self, request: &CallRequest<'_>, target: Target) -> Result<SentCall, GatewayError> {
        let mut slot = self.lock_running();
        let generation = match target {
            Target::Any => self.ensure_started(&mut slot, request.method)?,
            Target::Started(generation) => {
                if slot.is_none() || self.generation.load(Ordering::SeqCst) != generation {
                    return Err(GatewayError::Unavailable("sidecar was replaced".to_owned()));
                }
                generation
            }
        };
        let Some(running) = slot.as_mut() else {
            return Err(GatewayError::Unavailable("sidecar vanished".to_owned()));
        };
        let sent = self.write_request(running, generation, request);
        if let Err(error) = &sent {
            tracing::warn!(method = request.method, %error, "discarding sidecar after a failed write");
            self.discard_slot(&mut slot);
        }
        sent
    }

    /// Starts a sidecar if none runs (repeating the startup calls); returns its generation.
    fn ensure_started(
        &self,
        slot: &mut Option<RunningSidecar>,
        method: &str,
    ) -> Result<u64, GatewayError> {
        if take_if_exited(slot) {
            self.pid.store(0, Ordering::SeqCst);
        }
        if slot.is_some() {
            return Ok(self.generation.load(Ordering::SeqCst));
        }
        if let Some(error) = missing_sidecar_error(method) {
            return Err(error);
        }
        if self.closed.load(Ordering::SeqCst) {
            return Err(GatewayError::Unavailable("the app is closing".to_owned()));
        }
        let mut fresh = start_sidecar(&self.config)?;
        let generation = self.generation.load(Ordering::SeqCst) + 1;
        self.pid.store(fresh.pid, Ordering::SeqCst);
        self.replay_startup_calls(&mut fresh, generation);
        *slot = Some(fresh);
        self.generation.store(generation, Ordering::SeqCst);
        Ok(generation)
    }

    /// Repeats the remembered startup calls on a sidecar that has just been started.
    #[tracing::instrument(level = "debug", skip_all)]
    fn replay_startup_calls(&self, running: &mut RunningSidecar, generation: u64) {
        let calls = self
            .startup_calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for call in calls.iter() {
            let request = CallRequest {
                method: &call.method,
                params: &call.params,
                timeout: call.timeout,
            };
            let outcome = self
                .write_request(running, generation, &request)
                .and_then(|sent| self.wait(&sent, &request));
            match outcome {
                Ok(_) => {
                    tracing::info!(method = %call.method, "repeated a startup call on the new sidecar")
                }
                Err(error) => {
                    tracing::warn!(method = %call.method, %error, "a startup call failed on the new sidecar")
                }
            }
        }
    }

    /// Registers the waiter, then writes the request line (a reply cannot beat its waiter).
    fn write_request(
        &self,
        running: &mut RunningSidecar,
        generation: u64,
        request: &CallRequest<'_>,
    ) -> Result<SentCall, GatewayError> {
        let id = self.next_request_id.fetch_add(1, Ordering::Relaxed);
        let reply = running.router.expect(id)?;
        let line = encode_request(id, request.method, request.params);
        let written = writeln!(running.stdin, "{line}").and_then(|()| running.stdin.flush());
        if let Err(source) = written {
            running.router.forget(id);
            return Err(GatewayError::Transport(format!(
                "cannot write request: {source}"
            )));
        }
        Ok(SentCall {
            id,
            generation,
            router: Arc::clone(&running.router),
            reply,
        })
    }

    /// Waits for the reply without any lock; a call that stops waiting is forgotten by the router.
    fn wait(&self, sent: &SentCall, request: &CallRequest<'_>) -> Result<Value, GatewayError> {
        let pending = PendingCall {
            id: sent.id,
            method: request.method,
            timeout: request.timeout,
            hold: &self.hold,
        };
        let outcome = await_reply(&sent.reply, &pending);
        if outcome.is_err() {
            sent.router.forget(sent.id);
        }
        outcome
    }

    /// A sidecar whose output ended is discarded; after a timeout the call is cancelled in the
    /// sidecar, and after a timeout or a busy refusal the sidecar must answer `ping` to stay.
    fn after_failure(&self, sent: &SentCall, method: &str, error: &GatewayError) {
        match error {
            GatewayError::Transport(_) => {
                self.discard_if_current(sent.generation, method, "its output ended");
            }
            GatewayError::Timeout { .. } => {
                self.cancel_in_sidecar(sent);
                self.check_alive(sent.generation, method);
            }
            GatewayError::Remote { kind, .. } if kind == BUSY_ERROR => {
                self.check_alive(sent.generation, method);
            }
            _ => {}
        }
    }

    /// Asks the sidecar to give up `sent`; its answer is not awaited (nobody waits for it).
    fn cancel_in_sidecar(&self, sent: &SentCall) {
        let params = json!({ "id": sent.id });
        let cancel = CallRequest {
            method: CANCEL_METHOD,
            params: &params,
            timeout: self.alive_check_timeout,
        };
        match self.send(&cancel, Target::Started(sent.generation)) {
            Ok(written) => written.router.forget(written.id),
            Err(error) => tracing::debug!(%error, "could not cancel the call in the sidecar"),
        }
    }

    /// Pings the sidecar of `generation`; one that does not answer in time is discarded.
    fn check_alive(&self, generation: u64, after: &str) {
        let ping = CallRequest {
            method: "ping",
            params: &Value::Null,
            timeout: self.alive_check_timeout,
        };
        let answered = self
            .send(&ping, Target::Started(generation))
            .and_then(|sent| self.wait(&sent, &ping));
        match answered {
            Ok(_) => tracing::debug!(method = after, "the sidecar still answers; keeping it"),
            Err(GatewayError::Unavailable(_)) => {} // already replaced or stopped
            Err(error) => {
                tracing::warn!(method = after, %error, "the sidecar does not answer ping");
                self.discard_if_current(generation, after, "it does not answer");
            }
        }
    }

    /// Discards the sidecar only if it is still the one of `generation`.
    fn discard_if_current(&self, generation: u64, method: &str, why: &str) {
        let mut slot = self.lock_running();
        if slot.is_some() && self.generation.load(Ordering::SeqCst) == generation {
            tracing::warn!(method, why, "discarding the sidecar");
            self.discard_slot(&mut slot);
        }
    }

    fn discard_slot(&self, slot: &mut Option<RunningSidecar>) {
        discard(slot);
        self.pid.store(0, Ordering::SeqCst);
    }
}

impl RpcTransport for SidecarProcessTransport {
    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, GatewayError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(GatewayError::Unavailable("the app is closing".to_owned()));
        }
        let request = CallRequest {
            method,
            params: &params,
            timeout,
        };
        match self.attempt(&request) {
            Err(error @ GatewayError::Transport(_))
                if !is_per_process_method(method) && !self.closed.load(Ordering::SeqCst) =>
            {
                tracing::warn!(method, %error, "the sidecar failed under the call; retrying once");
                self.attempt(&request)
            }
            outcome => outcome,
        }
    }

    fn start_afresh(&self) {
        self.discard_slot(&mut self.lock_running());
    }

    fn shutdown(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let pid = self.pid.swap(0, Ordering::SeqCst);
        if pid != 0 {
            tracing::info!(
                pid,
                "closing: stopping the sidecar and everything it started"
            );
            crate::sidecar_process_kill::kill_process_tree(pid);
        } else {
            tracing::info!("closing: the sidecar was not running, nothing to stop");
        }
        // The calls waiting on it hear the end of its output; reap the child here.
        discard(&mut self.lock_running());
        if let Some(home) = &self.home {
            home.release();
        }
    }

    fn extend_call_deadline(&self, extra: Duration) {
        self.hold.extend(extra);
    }

    fn remember_setting_for_restart(&self, method: &str, params: Value, timeout: Duration) {
        let mut calls = self
            .startup_calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        calls.retain(|call| call.method != method);
        calls.push(StartupCall {
            method: method.to_owned(),
            params,
            timeout,
        });
    }

    fn remember_for_restart(&self, method: &str, params: Value, timeout: Duration) {
        let mut calls = self
            .startup_calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !calls
            .iter()
            .any(|call| call.method == method && call.params == params)
        {
            calls.push(StartupCall {
                method: method.to_owned(),
                params,
                timeout,
            });
        }
    }

    fn forget_for_restart(&self, method: &str, params: &Value) {
        let mut calls = self
            .startup_calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        calls.retain(|call| !(call.method == method && same_extension_load(&call.params, params)));
    }
}

impl Drop for SidecarProcessTransport {
    fn drop(&mut self) {
        discard(&mut self.lock_running());
    }
}

#[tracing::instrument(level = "debug", skip_all)]
fn discard(slot: &mut Option<RunningSidecar>) {
    if let Some(mut running) = slot.take() {
        discard_running(&mut running);
    }
}
