# extension_runtime

Runs each loaded `.cs3` in its own out-of-process JVM sidecar and exposes them through
`ProviderGateway` (`PluginWorkerPool`). JSON-lines RPC over stdin/stdout; on crash or
timeout the process is killed and restarted on the next call, replaying remembered
startup calls (`load_extension`, settings).

## PluginWorkerPool

`ProviderGateway` with one sidecar JVM per plugin file:

- Routes by provider name and by link-search id; `extract` fans out across live workers;
  `take_added_repositories` merges.
- **Resident limit** (`plugin_worker_limit`, default 1 in `PluginWorkerPool::new`; `0` =
  unlimited): excess workers are parked (JVM stopped; providers stay listed) and revived
  on first call. Workers with an open link search are not parked.
- Trusted plugins use `SidecarLaunchConfig::without_os_fs_sandbox` (skip AppContainer /
  Landlock; keep heap and Job/rlimit). Windows starts the worker JVM directly without a console. Untrusted workers keep the OS filesystem jail.
- Forks every child on a long-lived `SidecarSpawner` thread so Linux
  `PR_SET_PDEATHSIG(SIGKILL)` tracks the pool, not a short-lived UI worker thread.

## Sidecar process

| Piece | Role |
|---|---|
| `SidecarLaunchConfig` | `CS_SIDECAR_HOME` / `CS_SIDECAR_JAVA_HOME`, `-Xmx512m`, data dir, UTF-8 I/O; `with_data_dir` enables `os_fs_sandbox` |
| `SidecarProcessTransport` | Lazy start, kill-on-timeout, restart + startup replay |
| `RpcProviderGateway` | Maps RPC replies to `ProviderGateway`; each reply's type is in `sidecar_replies.rs`, and `check_reply(method, value)` reads a reply with it (for tools) |

**Windows:** untrusted → AppContainer (fail-closed) + Job Object (memory cap, kill-on-close);
trusted / tests → Job Object only. The AppContainer JVM is created with **strict handle checks off**
(`sidecar_process_mitigation.rs`): Windows turns them on for AppContainer processes by itself, and then any
use of a closed handle ends the process, while the JDK cancels a blocking connect or read by closing the
socket's handle from another thread. With the check on, a cancelled or timed-out request killed the whole
plugin. The policy is read back before the JVM resumes and logged (a warning if Windows kept it on).
Live proof: `sidecar_app_container_launch_tests.rs` (`--ignored`; a JVM closing sockets mid-connect inside
the AppContainer survives, and crashed with `0xc0000008` before).

**A crashing plugin JVM** (`jvm_crash_report.rs`): HotSpot prints its fatal-error header on stdout, the
reply channel, and no JVM option moves it. The stdout reader logs it once as the plugin's crash (problem,
faulting frame, report path) instead of passing it to a waiting call, and `-XX:ErrorFile` puts the full
report in `<data>/sidecar/hs_err_pid<pid>.log`.

**Linux:** untrusted + data dir → Landlock allow-list + `RLIMIT_AS` + process group +
headless AWT; trusted + data dir → rlimit/pgid/headless without Landlock. Tests without
`data.dir` stay plain spawn.

**Public API:** see `src/lib.rs` (`PluginWorkerPool`, `SidecarLaunchConfig`,
`SidecarProcessTransport`, `RpcProviderGateway`, `SidecarSpawner`, `delete_sidecar_app_container`, `check_reply`).

**Test:** `cargo test -p extension_runtime` (feature `test-support` for `fake_sidecar`).
