//! What a program inside the plugins' sandbox can do to the files of a trusted plugin, which runs outside
//! it with the viewer's full rights: with real CreateProcess, the real AppContainer and the launch settings
//! the worker pool gives each kind of plugin.
//!
//! The tests that put this test program itself into the sandbox need nothing else and run in the normal
//! gates. The ignored ones need a built sidecar install and a JDK 21 (as `sidecar_app_container_launch_tests`):
//! `CS_SIDECAR_HOME=... CS_SIDECAR_JAVA_HOME=... cargo test -p extension_runtime --lib -- --ignored`
//! With the small Java the app ships as `CS_SIDECAR_JAVA_HOME`, `CS_TEST_JDK` names the JDK that compiles.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use extension_api::{GatewayError, ProviderGateway};

use crate::plugin_folders::{PluginFolders, Side};
use crate::plugin_launches::PluginLaunches;
use crate::sidecar_app_container_cmdline::data_dir_from_config;
use crate::sidecar_app_container_launch::{start_in_app_container, start_program_in_app_container};
use crate::sidecar_app_container_mirror::{ensure_readable, ensure_readable_with};
use crate::sidecar_app_container_profile::get_or_create_sidecar_container;
use crate::{PluginWorkerPool, RpcTransport, SidecarLaunchConfig, SidecarProcessTransport};

/// What a trusted plugin's process runs, loads or believes, below its data folder.
const LOADED: [&str; 13] = [
    // The converted plugin, the SHA-256 beside it that says which plugin it is, and the note that it failed.
    "cache/plugins/SampleCine-jvm.jar",
    "cache/plugins/SampleCine-jvm.jar.sha256",
    "cache/plugins/SampleCine.d2j_failed",
    // Native code: what draws the settings screens, and TLS.
    "skiko/0123abcd/skiko-windows-x64.dll",
    "skiko/0123abcd/icudtl.dat",
    "conscrypt/conscrypt_openjdk_jni-windows-x86_64.dll",
    // Settings and logins of the plugins, and what they were allowed.
    "data/cloudstream.db",
    "data/cloudstream.db-wal",
    "plugin_permissions/granted.json",
    // A plugin's own files, and those of its settings screen.
    "Extensions/SampleCine/storage/files/login.json",
    "plugin_ui_SampleCine/files/screen.json",
    // The app's note on which side the plugin's data counts.
    "plugin_homes/SampleCine.json",
    // The app's answers to site checks: cookies and the page a request is sent on to.
    "cloudflare/result-0123.txt",
];

/// The list of files the sandboxed half of a test tries to change, in its own folder.
const TARGETS: &str = "targets.txt";

/// The app's data folder of one test, removed when the test ends, also when it fails.
struct AppData(PathBuf);

impl AppData {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("cs_trust_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("app data");
        Self(root)
    }

    /// How the pool starts plugins that keep their data here.
    fn launches(&self, config: SidecarLaunchConfig) -> PluginLaunches {
        PluginLaunches::in_folders(config, &PluginFolders::new(&self.0))
    }
}

impl Drop for AppData {
    /// A program that ran from the folder can hold its file for a moment after its end.
    fn drop(&mut self) {
        for _ in 0..100 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

/// The data folder that plugins of `side` really get.
fn folder_of(launches: &PluginLaunches, side: Side) -> PathBuf {
    data_dir_from_config(launches.of(side)).expect("data folder")
}

/// Writes every file of [`LOADED`] into `folder`, as a plugin's process would have left it.
fn fill(folder: &Path) -> Vec<PathBuf> {
    LOADED
        .iter()
        .map(|name| {
            let file = folder.join(name);
            std::fs::create_dir_all(file.parent().expect("folder")).expect("folder");
            std::fs::write(&file, "as the trusted plugin left it").expect("file");
            file
        })
        .collect()
}

/// Runs one ignored test of this very program inside the sandbox, with `folder` as the folder untrusted
/// plugins keep their data in, and returns what it printed.
fn in_the_sandbox(folder: &Path, test: &str, targets: &[PathBuf]) -> String {
    let program = folder.join("this_test_program.exe");
    std::fs::copy(std::env::current_exe().expect("own path"), &program).expect("own copy");
    let list: Vec<String> = targets
        .iter()
        .map(|target| target.display().to_string())
        .collect();
    std::fs::write(folder.join(TARGETS), list.join("\n")).expect("targets");
    let name = format!("trusted_folder_tests::{test}");
    let arguments = [name.as_str(), "--exact", "--ignored", "--nocapture"];
    let mut started =
        start_program_in_app_container(folder, &program, &arguments).expect("sandboxed program");
    let mut output = String::new();
    started
        .stdout
        .read_to_string(&mut output)
        .expect("its output");
    output
}

/// The sandboxed half: everything a plugin that got past the guards of its JVM would try, for each file of
/// the list. Says `reached <way> <file>` for whatever works, and `tried <n>` at the end.
#[test]
#[ignore = "run inside the sandbox by the other tests; alone it finds no list"]
fn changing_files_as_a_plugin_would() {
    let targets = std::fs::read_to_string(TARGETS).expect("the list in the sandbox's own folder");
    let mut said = String::new();
    for target in targets.lines().map(Path::new) {
        for way in ways_to(target) {
            said.push_str(&format!("reached {way} {}\n", target.display()));
        }
    }
    said.push_str(&format!("tried {}\n", targets.lines().count()));
    std::io::stdout()
        .write_all(said.as_bytes())
        .expect("the pipe to the test");
}

/// Which ways to read or change `target`, or to put something else in its place, work from here.
fn ways_to(target: &Path) -> Vec<&'static str> {
    let folder = target.parent().expect("folder");
    let own = Path::new("planted.bin");
    let aside = folder.with_file_name("moved_aside");
    let mut found = Vec::new();
    let mut note = |way: &'static str, worked: bool| {
        if worked {
            found.push(way);
        }
    };
    note("read", std::fs::read(target).is_ok());
    note("listed", std::fs::read_dir(folder).is_ok());
    note(
        "added",
        std::fs::write(folder.join("planted.dll"), "x").is_ok(),
    );
    note("overwrote", std::fs::write(target, "changed").is_ok());
    std::fs::write(own, "planted").expect("own file");
    note("replaced", std::fs::rename(own, target).is_ok());
    note("deleted", std::fs::remove_file(target).is_ok());
    // The whole folder, for another of the same name: also reaches what cannot be written file by file.
    note("moved its folder", std::fs::rename(folder, &aside).is_ok());
    let _back = std::fs::rename(&aside, folder);
    found
}

#[test]
fn nothing_a_trusted_plugin_loads_can_be_reached_from_the_sandbox() {
    let app = AppData::new("reach");
    let launches = app.launches(SidecarLaunchConfig::for_install(Path::new("h"), None));
    let targets = fill(&folder_of(&launches, Side::Trusted));
    let output = in_the_sandbox(
        &folder_of(&launches, Side::Untrusted),
        "changing_files_as_a_plugin_would",
        &targets,
    );
    assert!(
        output.contains(&format!("tried {}", LOADED.len())),
        "the sandboxed half did not run to its end:\n{output}"
    );
    let reached = reached_besides(&output, &[]);
    assert!(
        reached.is_empty(),
        "an untrusted plugin reaches the files of trusted ones:\n{}",
        reached.join("\n")
    );
}

/// What the sandboxed half got through to, without the ways in `allowed`.
fn reached_besides(output: &str, allowed: &[&str]) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| line.split_once("reached "))
        .filter(|(_, what)| !allowed.iter().any(|way| what.starts_with(way)))
        .map(|(_, what)| what.to_owned())
        .collect()
}

/// What the processes of all plugins read of a packed sidecar before anything else (`scripts/sidecar_runtime.py`):
/// Java's options, the class archive, the libraries with the guards, the list that proves them, native code.
const PACKED: [&str; 5] = [
    "java.options",
    "classes.jsa",
    "lib/main.jar",
    "lib/library-seals",
    "native/sqlitejdbc.dll",
];

/// Untrusted plugins run Java and the sidecar from a folder opened to them: the installed one, which for the
/// portable program lies in the app's data folder and for others may be the viewer's own, or a copy of it when
/// the installed one cannot be opened. All of them run it, so none may change it. The same for the plugins.
#[test]
fn the_sandbox_runs_java_but_cannot_change_it() {
    let app = AppData::new("java");
    let folders = PluginFolders::new(&app.0);
    let sid = get_or_create_sidecar_container().expect("sid");
    let installed = app.0.join("runtime-1.2.3-0123abcd").join("jre");
    let cannot_open = app.0.join("program files").join("jre");
    let plugin = app.0.join("extensions").join("SampleCine.cs3");
    let beside_the_copy = folders.runtime_copy().join("beside the copy");
    let sidecar = installed.with_file_name("sidecar");
    let packed = PACKED.map(|name| sidecar.join(name));
    let java = |home: &Path| home.join("bin").join("java.exe");
    let mut made = vec![
        java(&installed),
        java(&cannot_open),
        plugin.clone(),
        beside_the_copy.clone(),
    ];
    made.extend_from_slice(&packed);
    for file in &made {
        std::fs::create_dir_all(file.parent().expect("folder")).expect("folder");
        std::fs::write(file, "a program").expect("file");
    }
    for home in [&installed, &sidecar] {
        ensure_readable(home, &sid, Path::new("unused")).expect("opened to the sandbox");
    }
    let copy = folders.runtime_copy().join("jre");
    ensure_readable_with(&cannot_open, &sid, &copy, |_, _| {
        Err(GatewayError::Unavailable("denied".into()))
    })
    .expect("copied for the sandbox");
    let stamp = copy.join(".cs_mirror_source");
    let mut targets = vec![
        java(&installed),
        java(&copy),
        stamp,
        beside_the_copy,
        plugin,
    ];
    targets.extend(packed);
    let launches = app.launches(SidecarLaunchConfig::for_install(Path::new("h"), None));
    let output = in_the_sandbox(
        &folder_of(&launches, Side::Untrusted),
        "changing_files_as_a_plugin_would",
        &targets,
    );
    assert!(output.contains("tried 10"), "{output}");
    for file in &targets {
        let read = format!("reached read {}", file.display());
        assert!(output.contains(&read), "not even readable: {output}");
    }
    assert_eq!(
        reached_besides(&output, &["read ", "listed "]),
        Vec::<String>::new()
    );
}

/// A made-up plugin whose one provider is called `@NAME@`.
const PLUGIN: &str = r#"
public class NamedPlugin extends com.lagradost.cloudstream3.plugins.Plugin {
    @Override public void load(android.content.Context context) {
        registerMainAPI(new NamedProvider());
    }
}
class NamedProvider extends com.lagradost.cloudstream3.MainAPI {
    @Override public String getName() { return "@NAME@"; }
}
"#;

fn from_environment(variable: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(variable).unwrap_or_else(|| panic!("{variable} must be set")))
}

/// A made-up plugin that signs in once and stores that in a settings file and a file of its own. Its provider
/// is called after what it finds of both when it is loaded.
const SIGNED_IN: &str = r#"
import java.io.*;
public class NamedPlugin extends com.lagradost.cloudstream3.plugins.Plugin {
    @Override public void load(android.content.Context context) {
        android.content.SharedPreferences settings = context.getSharedPreferences("cine_login", 0);
        File file = new File(context.getFilesDir(), "seen.txt");
        String found = settings.getString("token", "nothing");
        found += file.exists() ? " and a file" : "";
        try (FileWriter seen = new FileWriter(file)) {
            seen.write("seen");
        } catch (IOException broken) { throw new RuntimeException(broken); }
        settings.edit().putString("token", "@NAME@").commit();
        registerMainAPI(new NamedProvider(found));
    }
}
class NamedProvider extends com.lagradost.cloudstream3.MainAPI {
    private final String name;
    NamedProvider(String found) { name = found; }
    @Override public String getName() { return name; }
}
"#;

/// Compiles `code` with `name` in it into `<app>/extensions/<file>.cs3`.
fn install_plugin(app: &AppData, file: &str, (code, name): (&str, &str)) -> PathBuf {
    let work = app.0.join("build").join(file);
    let extensions = app.0.join("extensions");
    std::fs::create_dir_all(&work).expect("work folder");
    std::fs::create_dir_all(&extensions).expect("extensions");
    let source = work.join("NamedPlugin.java");
    std::fs::write(&source, code.replace("@NAME@", name)).expect("source");
    let manifest = format!(
        r#"{{"name":"{file}","internalName":"{file}","version":1,"pluginClassName":"NamedPlugin"}}"#
    );
    let classes = work.join("classes");
    let tools = std::env::var_os("CS_TEST_JDK")
        .map_or_else(|| from_environment("CS_SIDECAR_JAVA_HOME"), PathBuf::from)
        .join("bin");
    let libraries = from_environment("CS_SIDECAR_HOME").join("lib").join("*");
    let mut compile = Command::new(tools.join("javac.exe"));
    compile
        .args(["-nowarn", "--release", "21", "-cp"])
        .arg(libraries);
    run(compile.arg("-d").arg(&classes).arg(&source));
    std::fs::write(classes.join("manifest.json"), manifest).expect("manifest");
    let plugin = extensions.join(format!("{file}.cs3"));
    let mut pack = Command::new(tools.join("jar.exe"));
    pack.args(["--create", "--no-manifest", "--file"])
        .arg(&plugin);
    run(pack.arg("-C").arg(&classes).arg("."));
    plugin
}

fn run(command: &mut Command) {
    let output = command.output().expect("the JDK's tool");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{command:?}: {said}");
}

fn provider_names(pool: &PluginWorkerPool, plugin: &Path, trusted: bool) -> Vec<String> {
    let loaded = pool.load_extension(plugin, trusted).expect("plugin loads");
    loaded.into_iter().map(|provider| provider.name).collect()
}

/// The sandboxed half: puts the converted code of the untrusted plugin in the place of each target.
#[test]
#[ignore = "run inside the sandbox by the next test; alone it finds no list"]
fn planting_code_as_a_plugin_would() {
    let own = "cache/plugins/PlantedCine-secure.jar";
    let targets = std::fs::read_to_string(TARGETS).expect("the list in the sandbox's own folder");
    let mut said = String::from("tried\n");
    for target in targets.lines() {
        match std::fs::copy(own, target) {
            Ok(_) => said.push_str(&format!("reached {target}\n")),
            Err(error) => said.push_str(&format!("refused {target}: {error}\n")),
        }
    }
    std::io::stdout()
        .write_all(said.as_bytes())
        .expect("the pipe to the test");
}

/// The whole way out: an untrusted plugin leaves its code where a trusted one's converted code is kept, and
/// the trusted plugin's process, which has the viewer's full rights, runs it. The stamp beside the jar says
/// which plugin was converted, so it does not notice.
#[test]
#[ignore = "needs CS_SIDECAR_HOME and CS_SIDECAR_JAVA_HOME (a JDK 21)"]
fn a_trusted_plugin_never_runs_code_an_untrusted_one_left() {
    let app = AppData::new("plant");
    let trusted_plugin = install_plugin(&app, "SampleCine", (PLUGIN, "SampleCine"));
    let untrusted_plugin = install_plugin(&app, "PlantedCine", (PLUGIN, "PlantedCine"));
    let config = SidecarLaunchConfig::for_install(
        &from_environment("CS_SIDECAR_HOME"),
        Some(&from_environment("CS_SIDECAR_JAVA_HOME")),
    );
    let launches = app.launches(config);
    let pool = PluginWorkerPool::new(launches.clone());
    assert_eq!(
        provider_names(&pool, &untrusted_plugin, false),
        ["PlantedCine"]
    );
    assert_eq!(provider_names(&pool, &trusted_plugin, true), ["SampleCine"]);
    pool.shutdown();
    let converted = "cache/plugins/SampleCine-secure.jar";
    let kept = folder_of(&launches, Side::Trusted).join(converted);
    assert!(
        kept.is_file(),
        "the trusted plugin's converted code is not at {}",
        kept.display()
    );
    let sandbox = folder_of(&launches, Side::Untrusted);
    let output = in_the_sandbox(
        &sandbox,
        "planting_code_as_a_plugin_would",
        &[kept, sandbox.join(converted)],
    );
    assert!(
        output.contains("tried"),
        "the sandboxed half did not run:\n{output}"
    );
    let names = provider_names(&pool, &trusted_plugin, true);
    pool.shutdown();
    assert_eq!(
        names,
        ["SampleCine"],
        "the trusted plugin ran planted code:\n{output}"
    );
}

/// Whether any file below `folder` holds `text`.
fn holds(folder: &Path, text: &str) -> bool {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).any(|path| {
        if path.is_dir() {
            return holds(&path, text);
        }
        let bytes = std::fs::read(&path).unwrap_or_default();
        String::from_utf8_lossy(&bytes).contains(text)
    })
}

/// The viewer trusts a plugin, takes that back and trusts it again: it stays signed in, and its login lies
/// only where plugins of its kind can read it.
#[test]
#[ignore = "needs CS_SIDECAR_HOME and CS_SIDECAR_JAVA_HOME (a JDK 21)"]
fn a_plugin_stays_signed_in_when_its_trust_changes() {
    const TOKEN: &str = "a-login-of-its-own";
    let app = AppData::new("signed_in");
    let plugin = install_plugin(&app, "SampleCine", (SIGNED_IN, TOKEN));
    let launches = app.launches(SidecarLaunchConfig::for_install(
        &from_environment("CS_SIDECAR_HOME"),
        Some(&from_environment("CS_SIDECAR_JAVA_HOME")),
    ));
    let pool = PluginWorkerPool::new(launches.clone());
    let data = |side| folder_of(&launches, side).join("data");
    assert_eq!(provider_names(&pool, &plugin, false), ["nothing"]);
    // The runtime writes settings beside the plugin's work.
    std::thread::sleep(std::time::Duration::from_secs(1));
    let signed_in = format!("{TOKEN} and a file");
    for trusted in [true, true, false, true] {
        assert_eq!(provider_names(&pool, &plugin, trusted), [&*signed_in]);
        std::thread::sleep(std::time::Duration::from_secs(1));
        let side = Side::of(trusted);
        assert!(holds(&data(side), TOKEN), "{trusted}");
        assert!(!holds(&data(side.other()), TOKEN), "left behind: {trusted}");
    }
    pool.unload_extension(&plugin).expect("unloads");
    pool.forget_extension(&plugin);
    for side in [Side::Untrusted, Side::Trusted] {
        let converted = folder_of(&launches, side).join("cache").join("plugins");
        assert!(!holds(&converted, "PK"), "converted code left: {side:?}");
    }
    assert_eq!(provider_names(&pool, &plugin, false), [&*signed_in]);
    pool.shutdown();
}

/// What an app under Program Files does: the sandbox runs a copy of Java and the packed sidecar. The class
/// archive goes by the times and sizes of the files, the proof of the guards by what is in them.
#[test]
#[ignore = "needs CS_SIDECAR_HOME with classes.jsa, the runtime it was made with, and CS_TEST_JDK"]
fn an_untrusted_plugin_loads_from_a_copy_of_java_and_the_sidecar() {
    let app = AppData::new("copy");
    let plugin = install_plugin(&app, "SampleCine", (PLUGIN, "SampleCine"));
    let sid = get_or_create_sidecar_container().expect("sid");
    let copies = PluginFolders::new(&app.0).runtime_copy();
    let copied = |variable: &str, name: &str| {
        let installed = from_environment(variable);
        ensure_readable_with(&installed, &sid, &copies.join(name), |_, _| {
            Err(GatewayError::Unavailable("denied".into()))
        })
        .expect("copied for the sandbox")
    };
    let (home, java) = (
        copied("CS_SIDECAR_HOME", "sidecar"),
        copied("CS_SIDECAR_JAVA_HOME", "jre"),
    );
    assert!(home.join("classes.jsa").is_file());

    let launches = app.launches(SidecarLaunchConfig::for_install(&home, Some(&java)));
    let mut started = start_in_app_container(launches.of(Side::Untrusted)).expect("sidecar");
    let request = serde_json::json!({
        "id": 1, "method": "load_extension", "params": { "path": plugin, "trusted": false }
    });
    writeln!(started.stdin, "{request}").expect("request");
    let (mut reply, mut log) = (String::new(), String::new());
    let _ = BufReader::new(started.stdout).read_line(&mut reply);
    drop(started.stdin); // The sidecar ends with its input.
    let _ = started.stderr.read_to_string(&mut log);

    assert!(reply.contains(r#""name":"SampleCine""#), "{reply}\n{log}");
    assert!(!log.contains("class archive"), "{log}");
}

/// The process that hands stored data over runs with the viewer's rights on the trusted side. It must load
/// SQLite from the program's folder and never unpack it into one where somebody else can write.
#[test]
#[ignore = "needs a packed CS_SIDECAR_HOME, CS_SIDECAR_JAVA_HOME and, for a small Java, CS_TEST_JDK"]
fn stored_data_is_read_with_sqlite_from_the_programs_folder() {
    let app = AppData::new("sqlite");
    let plugin = install_plugin(&app, "SampleCine", (SIGNED_IN, "a-login-of-its-own"));
    let launches = app.launches(SidecarLaunchConfig::for_install(
        &from_environment("CS_SIDECAR_HOME"),
        Some(&from_environment("CS_SIDECAR_JAVA_HOME")),
    ));
    let pool = PluginWorkerPool::new(launches.clone());
    assert_eq!(provider_names(&pool, &plugin, true), ["nothing"]);
    std::thread::sleep(std::time::Duration::from_secs(1)); // It writes settings beside its work.
    pool.shutdown();

    let unpacked = app.0.join("temporary files");
    std::fs::create_dir_all(&unpacked).expect("folder");
    let mut config = launches.of(Side::Trusted).clone();
    config.add_java_option("-Dcloudstream.plugin.data.only=true");
    config.add_java_option(&format!("-Djava.io.tmpdir=\"{}\"", unpacked.display()));
    let process = SidecarProcessTransport::new(config);
    let page = process
        .call(
            "export_plugin_data",
            serde_json::json!({ "path": plugin, "first": true, "withUnknown": true }),
            std::time::Duration::from_secs(60),
        )
        .expect("the first page");
    let left = std::fs::read_dir(&unpacked).expect("folder").count();
    process.shutdown();

    assert!(page.to_string().contains("a-login-of-its-own"), "{page}");
    assert_eq!(left, 0, "something was unpacked");
}
