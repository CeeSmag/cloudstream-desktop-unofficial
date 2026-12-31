//! Live tests of the AppContainer launcher: real CreateProcess, real sandbox, real JVM.
//!
//! The tests that put this test program itself into the sandbox need nothing else and run in the normal
//! gates. The others are ignored there: they need a built sidecar install and a JDK 21 (some run a Java
//! source file, which needs the JDK's compiler, so `CS_SIDECAR_JAVA_HOME` must point at a JDK, not a JRE).
//! Run: `CS_SIDECAR_HOME=... CS_SIDECAR_JAVA_HOME=... cargo test -p extension_runtime --lib -- --ignored`

use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::sidecar_app_container_launch::{
    mitigation_flags, start_in_app_container, start_java_in_app_container,
    start_program_in_app_container, strict_handle_checks,
};
use crate::sidecar_child_programs::PROCESS_CHILD_PROCESS_POLICY;
use crate::sidecar_process_mitigation::StrictHandleChecks;
use crate::SidecarLaunchConfig;

/// Opens sockets towards a TEST-NET-1 address (RFC 5737: routed nowhere, so the connect hangs) and closes
/// each from another thread while it is still connecting: exactly what OkHttp does when a request is
/// cancelled or times out. Prints how many connects were cut by the close, then `survived`.
const CLOSE_DURING_CONNECT: &str = r#"
import java.net.InetSocketAddress;
import java.net.Socket;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicInteger;

public class CloseDuringConnect {
    public static void main(String[] args) throws Exception {
        int rounds = 400;
        AtomicInteger cut = new AtomicInteger();
        ExecutorService pool = Executors.newFixedThreadPool(32);
        CountDownLatch done = new CountDownLatch(rounds);
        for (int round = 0; round < rounds; round++) {
            pool.submit(() -> {
                try (Socket socket = new Socket()) {
                    Thread closer = new Thread(() -> {
                        try {
                            Thread.sleep(ThreadLocalRandom.current().nextInt(1, 25));
                            socket.close();
                        } catch (Exception ignored) {
                        }
                    });
                    closer.start();
                    try {
                        socket.connect(new InetSocketAddress("192.0.2.1", 9), 2000);
                    } catch (Exception closedOrRefused) {
                        if (socket.isClosed()) {
                            cut.incrementAndGet();
                        }
                    }
                    closer.join();
                } catch (Exception ignored) {
                } finally {
                    done.countDown();
                }
            });
        }
        done.await();
        pool.shutdown();
        System.out.println("cut=" + cut.get());
        System.out.println("survived");
    }
}
"#;

fn java_home() -> PathBuf {
    std::env::var_os("CS_SIDECAR_JAVA_HOME")
        .or_else(|| std::env::var_os("JAVA_HOME"))
        .map(PathBuf::from)
        .filter(|path| path.join("bin").join("java.exe").is_file())
        .expect("JAVA_HOME or CS_SIDECAR_JAVA_HOME with java.exe")
}

fn sidecar_home() -> PathBuf {
    let home = std::env::var_os("CS_SIDECAR_HOME")
        .map(PathBuf::from)
        .filter(|path| path.join("bin").join("cs-sidecar.bat").is_file())
        .unwrap_or_else(|| PathBuf::from(r"C:\cs3d\repo\cs-sidecar\build\install\cs-sidecar"));
    assert!(
        home.join("lib").is_dir(),
        "sidecar install missing at {}",
        home.display()
    );
    home
}

/// A fresh data folder for one test, removed again by the caller.
fn data_dir(name: &str) -> PathBuf {
    let data = std::env::temp_dir().join(format!("cs_ac_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    data.join("sidecar")
}

fn config(data: &Path) -> SidecarLaunchConfig {
    SidecarLaunchConfig::for_install(&sidecar_home(), Some(&java_home())).with_data_dir(data)
}

/// Removes a test's folder. A program that ran from it can hold its file for a moment after its end.
fn remove(data: &Path) {
    let Some(root) = data.parent() else {
        return;
    };
    for _ in 0..100 {
        if std::fs::remove_dir_all(root).is_ok() || !root.exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
#[ignore = "needs CS_SIDECAR_HOME and a JDK 21 home"]
fn app_container_createprocess_starts_sidecar_jvm() {
    let data = data_dir("launch");
    let started = start_in_app_container(&config(&data));
    remove(&data);
    started.expect("CreateProcess inside AppContainer");
}

#[test]
#[ignore = "needs CS_SIDECAR_HOME and a JDK 21 home"]
fn a_sandboxed_sidecar_runs_without_strict_handle_checks() {
    let data = data_dir("handles");
    let started = start_in_app_container(&config(&data)).expect("sandboxed sidecar");
    let state = strict_handle_checks(started.process.as_raw_handle());
    drop(started);
    remove(&data);
    assert_eq!(
        state.expect("policy readable"),
        StrictHandleChecks::Off,
        "Windows turns strict handle checks on for AppContainer processes unless asked not to"
    );
}

#[test]
#[ignore = "needs CS_SIDECAR_HOME and a JDK 21 home"]
fn closing_a_socket_during_connect_does_not_end_a_sandboxed_jvm() {
    let data = data_dir("close_connect");
    std::fs::create_dir_all(&data).expect("data dir");
    let source = data.join("CloseDuringConnect.java");
    std::fs::write(&source, CLOSE_DURING_CONNECT).expect("program");
    let config = config(&data);
    let mut started =
        start_java_in_app_container(&config, &[&source.to_string_lossy()]).expect("sandboxed java");
    let mut output = String::new();
    let _ = started.stdout.read_to_string(&mut output);
    drop(started);
    remove(&data);
    assert!(
        output.contains("survived"),
        "the JVM died while a socket was closed mid-connect:\n{output}"
    );
    let cut = output
        .lines()
        .find_map(|line| line.strip_prefix("cut="))
        .and_then(|count| count.trim().parse::<u32>().ok())
        .unwrap_or_default();
    assert!(
        cut > 0,
        "no connect was cut by a close, so the race was not exercised (no network route?):\n{output}"
    );
}

/// Calls the installed sidecar's own `PluginJarStamp.record` from inside the sandbox, the way the
/// plugin loader does after converting a plugin, and prints whether the stamp was written. A stamp
/// that cannot be written makes every load convert the plugin again (about 12 s for a large one).
const STAMP_IN_SANDBOX: &str = r#"
import java.io.File;
import com.lagradost.runtime.loader.PluginJarStamp;

public class StampInSandbox {
    public static void main(String[] args) throws Exception {
        File folder = new File(args[0], "cache/plugins");
        folder.mkdirs();
        File jar = new File(folder, "SampleCine-jvm.jar");
        java.nio.file.Files.write(jar.toPath(), new byte[] {1, 2, 3});
        String digest = "ab".repeat(32);
        PluginJarStamp.INSTANCE.record(jar, digest);
        System.out.println("stamped=" + PluginJarStamp.INSTANCE.matches(jar, digest));
    }
}
"#;

/// Java says nothing about an archive it cannot use, but the sidecar does, on its log.
#[test]
#[ignore = "needs CS_SIDECAR_HOME with classes.jsa and as CS_SIDECAR_JAVA_HOME the runtime it was made with"]
fn a_sandboxed_sidecar_uses_its_class_archive() {
    assert!(sidecar_home().join("classes.jsa").is_file());
    let data = data_dir("archive");
    let mut started = start_in_app_container(&config(&data)).expect("sandboxed sidecar");
    let (mut reply, mut log) = (String::new(), String::new());
    started
        .stdin
        .write_all(b"{\"id\":1,\"method\":\"ping\",\"params\":{}}\n")
        .expect("request");
    let _ = BufReader::new(started.stdout).read_line(&mut reply);
    drop(started.stdin); // The sidecar ends with its input.
    let _ = started.stderr.read_to_string(&mut log);
    drop(started.process);
    remove(&data);
    assert!(reply.contains("pong"), "{reply}\n{log}");
    assert!(!log.contains("class archive"), "{log}");
}

#[test]
#[ignore = "needs CS_SIDECAR_HOME and a JDK 21 home"]
fn a_sandboxed_plugin_loader_can_stamp_its_converted_jar() {
    let data = data_dir("jar_stamp");
    std::fs::create_dir_all(&data).expect("data dir");
    let source = data.join("StampInSandbox.java");
    std::fs::write(&source, STAMP_IN_SANDBOX).expect("program");
    let classpath = sidecar_home().join("lib").join("*");
    let config = config(&data);
    let arguments = [
        "-cp",
        &classpath.to_string_lossy(),
        &source.to_string_lossy(),
        &data.to_string_lossy(),
    ];
    let mut started = start_java_in_app_container(&config, &arguments).expect("sandboxed java");
    let mut output = String::new();
    let _ = started.stdout.read_to_string(&mut output);
    drop(started);
    remove(&data);
    assert!(
        output.contains("stamped=true"),
        "the converted jar's stamp could not be written inside the sandbox:\n{output}"
    );
}

/// A harmless program every Windows has, readable from inside an AppContainer.
fn hostname_exe() -> PathBuf {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(windows).join("System32").join("hostname.exe")
}

/// The part of the test below that runs inside the sandbox: starts `hostname.exe` and says how it went.
#[test]
#[ignore = "run inside the sandbox by the next test; alone it only starts hostname.exe"]
fn starting_hostname_as_a_plugin_would() {
    let outcome = Command::new(hostname_exe())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .and_then(std::process::Child::wait_with_output);
    let said = match outcome {
        Ok(output) => format!("hostname ran: {}\n", output.status),
        Err(error) => format!("hostname refused: {error}\n"),
    };
    std::io::stdout()
        .write_all(said.as_bytes())
        .expect("the pipe to the test");
}

/// Runs one ignored test of this very program inside the sandbox and returns what it printed.
fn run_own_test_in_the_sandbox(folder: &str, test: &str) -> String {
    let data = data_dir(folder);
    std::fs::create_dir_all(&data).expect("data dir");
    let program = data.join("this_test_program.exe");
    std::fs::copy(std::env::current_exe().expect("own path"), &program).expect("own copy");
    let name = format!("sidecar_app_container_launch_tests::{test}");
    let arguments = [name.as_str(), "--exact", "--ignored", "--nocapture"];
    let mut started =
        start_program_in_app_container(&data, &program, &arguments).expect("sandboxed program");
    let mut output = String::new();
    started
        .stdout
        .read_to_string(&mut output)
        .expect("its output");
    drop(started);
    remove(&data);
    output
}

#[test]
fn a_sandboxed_program_cannot_start_another() {
    let output = run_own_test_in_the_sandbox("own", "starting_hostname_as_a_plugin_would");
    assert!(
        output.contains("hostname refused"),
        "a program was started from inside the sandbox, or the sandboxed test did not run:\n{output}"
    );
}

/// A launch or a search over all plugins starts several at the same moment. Windows breaks the container's
/// profile when two callers ask for it at once, and then starts nothing in it.
#[test]
fn programs_started_at_the_same_time_in_the_sandbox_all_start() {
    let data = data_dir("together");
    std::fs::create_dir_all(&data).expect("data dir");
    let failures: Vec<String> = std::thread::scope(|scope| {
        let starts: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    let start = || start_program_in_app_container(&data, &hostname_exe(), &[]);
                    (0..40).filter_map(|_| start().err()).collect::<Vec<_>>()
                })
            })
            .collect();
        starts
            .into_iter()
            .flat_map(|start| start.join().expect("thread"))
            .map(|error| error.to_string())
            .collect()
    });
    remove(&data);
    assert!(
        failures.is_empty(),
        "{} of 160 starts failed, as {:?}",
        failures.len(),
        failures.first()
    );
}

/// Asks the JVM for a program the plain way; the refusal comes from Windows, not from the JVM.
const PROGRAM_FROM_JAVA: &str = r#"
public class ProgramFromJava {
    public static void main(String[] args) throws Exception {
        try {
            Process process = new ProcessBuilder(args[0]).start();
            System.out.println("hostname ran: " + process.waitFor());
        } catch (java.io.IOException refused) {
            System.out.println("hostname refused: " + refused.getMessage());
        }
    }
}
"#;

#[test]
#[ignore = "needs CS_SIDECAR_HOME and a JDK 21 home"]
fn a_sandboxed_jvm_cannot_start_a_program() {
    let data = data_dir("java_program");
    std::fs::create_dir_all(&data).expect("data dir");
    let source = data.join("ProgramFromJava.java");
    std::fs::write(&source, PROGRAM_FROM_JAVA).expect("program");
    let hostname = hostname_exe();
    let arguments = [&*source.to_string_lossy(), &*hostname.to_string_lossy()];
    let mut started =
        start_java_in_app_container(&config(&data), &arguments).expect("sandboxed java");
    let flags = mitigation_flags(
        started.process.as_raw_handle(),
        PROCESS_CHILD_PROCESS_POLICY,
    );
    let mut output = String::new();
    let _ = started.stdout.read_to_string(&mut output);
    drop(started);
    remove(&data);
    assert_eq!(flags, Ok(1), "the policy as Windows shows it");
    assert!(output.contains("hostname refused"), "{output}");
}
