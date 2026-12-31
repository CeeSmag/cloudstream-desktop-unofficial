# extension_runtime

Runs each loaded `.cs3` in its own out-of-process JVM sidecar and exposes them through
`ProviderGateway` (`PluginWorkerPool`). JSON-lines RPC over stdin/stdout, several calls at
once per sidecar (see "Several calls at once" below); a sidecar that crashes, or stops
answering `ping` after a call timed out, is killed and restarted on the next call, replaying
remembered startup calls (`load_extension`, settings).

## PluginWorkerPool

`ProviderGateway` with one sidecar JVM per plugin file:

- Routes by provider name and by link-search id; `extract` fans out across live workers;
  `take_added_repositories` merges.
- **Resident limit & playback parking** (`plugin_worker_limit`, default 1 in `PluginWorkerPool::new`; `0` =
  unlimited; plus `park_idle_workers` after playback settles): idle workers are parked (JVM stopped; providers stay listed) and revived
  on first call. Workers with an open link search, video interceptor, intercepted body,
  extractor verifier job (`plugin_worker_interception.rs`), or live plugin settings UI
  session (`plugin_worker_settings_ui.rs`) are pinned and not parked.
- **Start on first use** (`register_parked`, `plugin_worker_starts.rs`): a plugin whose providers are
  known is registered without a process. Starts are entered per plugin, capped at the resident limit;
  an uninstall, update or shutdown ends a start under way and waits for it, so an old version never
  comes back. `load_extension_aside` runs one plugin beside Home's without parking it.
- **Two data folders** (`PluginLaunches`, `PluginFolders`; the rule is in `docs/PLUGIN_SETTINGS.md`):
  untrusted plugins keep their data in `<data>/sidecar`, trusted ones in `<data>/sidecar_trusted`, which the
  sandbox can neither read nor write. `PluginHomes::settle` runs before every process of a plugin and
  brings what it stored to its side (`plugin_data_move.rs`); only data moves, never code.
- Trusted plugins use `SidecarLaunchConfig::without_os_fs_sandbox` (skip AppContainer /
  Landlock; keep heap and Job/rlimit). Windows starts the worker JVM directly without a console. Untrusted workers keep the OS filesystem jail.
- Forks every child on a long-lived `SidecarSpawner` thread so Linux
  `PR_SET_PDEATHSIG(SIGKILL)` tracks the pool, not a short-lived UI worker thread.

## Sidecar process

| Piece | Role |
|---|---|
| `SidecarLaunchConfig` | `CS_SIDECAR_HOME` / `CS_SIDECAR_JAVA_HOME`, `-Xmx512m`, data dir, UTF-8 I/O; `with_data_dir` enables `os_fs_sandbox` |
| `SidecarProcessTransport` | Lazy start, several calls at once, cancel on timeout, restart of a stuck or dead sidecar + startup replay |
| `ReplyRouter` | Hands each reply line to the call waiting for its id; when the output ends, every waiting call hears it at once |
| `RpcProviderGateway` | Maps RPC replies to `ProviderGateway`; each reply's type is in `sidecar_replies.rs`, and `check_reply(method, value)` reads a reply with it (for tools) |

### Several calls at once

The sidecar (`CallRunner.kt`) runs up to 16 calls side by side and keeps 64 waiting; beyond that
a call is answered `Busy` at once. It answers in the order calls finish, one whole line per reply,
exactly once. `load_extension`, `unload_extension`, `plugin_settings` and `save_plugin_settings`
run alone (a fair read-write lock); `ping` and `set_debug_logging` never wait for them.

`SidecarProcessTransport` holds its lock only to start the sidecar, register the call's waiter
with the `ReplyRouter` and write the request; the call then waits on its own channel. So a plugin
waiting a minute for a site no longer holds back its other calls (a stream's requests next to the
same plugin's link search).

- **Timeout:** the call answers `Timeout`, the sidecar is sent `cancel_call {id}` (the call's
  thread is interrupted and it answers `Cancelled`, which nobody waits for), then `ping` with
  `ALIVE_CHECK_TIMEOUT` (10 s). Only a sidecar that does not answer is discarded.
- **Busy:** the call fails with `Remote { kind: "Busy" }` and the sidecar gets the same `ping`
  check (a sidecar whose threads are all stuck answers nothing else).
- **Output ended** (crash, kill): every waiting call gets `Transport` at once; calls not tied to
  that process (`is_per_process_method`) are sent once more to a fresh sidecar.
- Each sidecar has a generation: a late failure only ever discards the sidecar it was sent to.

Race tests: `reply_router_tests.rs`, `tests/sidecar_concurrent_calls.rs` (the fake sidecar answers
out of order like the real one; `freeze` stands for a stuck JVM), Kotlin `CallRunnerTest`.

**Windows:** untrusted → AppContainer (fail-closed) + Job Object (memory cap, kill-on-close);
trusted / tests → Job Object only. The AppContainer JVM is created with **strict handle checks off**
(`sidecar_process_mitigation.rs`): Windows turns them on for AppContainer processes by itself, and then any
use of a closed handle ends the process, while the JDK cancels a blocking connect or read by closing the
socket's handle from another thread. With the check on, a cancelled or timed-out request killed the whole
plugin. The policy is read back before the JVM resumes and logged (a warning if Windows kept it on).
Live proof: `sidecar_app_container_launch_tests.rs` (`--ignored`; a JVM closing sockets mid-connect inside
the AppContainer survives, and crashed with `0xc0000008` before).

**An untrusted plugin cannot start a program** (Windows, `sidecar_child_programs.rs`): its JVM is created with
the child process policy, read back before it resumes, and is alone in its job (active process limit 1; trusted
plugins and tests keep 16). If Windows takes the policy but does not show it on the process, the start fails.
A Windows that does not know the policy leaves the job's limit, with a warning. The policy also refuses the
console host, so the JVM starts without a console (`DETACHED_PROCESS`; with `CREATE_NO_WINDOW` a console
program then ends with `0xc0000142`). Proof: `a_sandboxed_program_cannot_start_another` runs the test program
itself in the AppContainer, without Java, in the normal gates.

**A crashing plugin JVM** (`jvm_crash_report.rs`): HotSpot prints its fatal-error header on stdout, the
reply channel, and no JVM option moves it. The stdout reader logs it once as the plugin's crash (problem,
faulting frame, report path) instead of passing it to a waiting call, and `-XX:ErrorFile` puts the full
report into the plugin's data folder (`hs_err_pid<pid>.log`).

**Linux:** untrusted + data dir → Landlock allow-list + `RLIMIT_AS` + process group +
headless AWT; trusted + data dir → rlimit/pgid/headless without Landlock. Tests without
`data.dir` stay plain spawn.

**Public API:** see `src/lib.rs` (`PluginWorkerPool`, `PluginLaunches`, `PluginFolders`, `SidecarLaunchConfig`,
`SidecarProcessTransport`, `RpcProviderGateway`, `SidecarSpawner`, `delete_sidecar_app_container`, `check_reply`).

**Test:** `cargo test -p extension_runtime` (feature `test-support` for `fake_sidecar`).
