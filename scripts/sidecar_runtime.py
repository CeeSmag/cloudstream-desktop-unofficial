#!/usr/bin/env python3
"""Makes the parts a plugin's process starts with: packed JARs, a small Java runtime and the class archive.

    python scripts/sidecar_runtime.py pack <Java 21> <sidecar folder>
    python scripts/sidecar_runtime.py java <sidecar folder> <folder for the runtime> [JDK 21 folder]
    python scripts/sidecar_runtime.py archive <Java runtime> <sidecar folder>
    python scripts/sidecar_runtime.py record <Java runtime> <sidecar folder> <plugin.cs3> <provider> <query>

``pack`` turns what Gradle installs, a hundred JARs, into the two the sidecar runs as, with the guards of the
sandbox inside the libraries (``LibraryPacker``). Untrusted plugins only load in a sidecar packed like that, so
every way to build one ends with it. ``java.options`` in the folder holds what Java has to be told about it.

``java`` links the runtime out of a JDK 21 of this PC (``jlink``), without a download, and proves that nothing is
missing: every part of Java the packed sidecar names is in it, and those that are only found by name while running
work (``RuntimeCheck.java``). Some Linux distributions leave the debug data in their JDK's native libraries, hundreds
of MB; it is left out. It exits with 3 when there is no JDK that can do it; the release scripts then ship
the whole runtime from Adoptium, as before.

``archive`` has the runtime that is shipped load the classes every plugin needs, those in
``sidecar/cs-sidecar/class-list.txt``, and store them ready to use in ``classes.jsa`` beside the sidecar's
JARs. Java takes the archive only with the very JARs and runtime it was made with, so this is the last
step before packing, and it is proved here: in a copy at another place the program must start with it, and
beside a changed JAR it must start without it and say so.

``record`` writes the list anew from one visit to a site of series with a plugin of the caller's choice: search,
title, links. Do that when ``archive`` says that much of the list is gone, after an update of the libraries.
"""
from __future__ import annotations

import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile
from collections.abc import Callable
from typing import Any

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
CLASS_LIST = REPO_ROOT / "sidecar/cs-sidecar/class-list.txt"
RUNTIME_CHECK = REPO_ROOT / "scripts/RuntimeCheck.java"
ARCHIVE = "classes.jsa"
OPTIONS = "java.options"
PACKER = "com.lagradost.runtime.library.LibraryPacker"
MAIN_CLASS = "sidecar.SidecarMainKt"
JAVA_VERSION = "21"
NO_JDK = 3
ELF_MAGIC = b"\x7fELF"
# More of the list than this may not be missing from the program.
MOST_MISSING = 0.1

# What the sidecar, its libraries and plugins use of Java (jdeps names most; the rest is loaded by name: time
# zones and texts of all languages, character sets, elliptic curves, DNS, ZIP file systems).
MODULES = (
    "java.base java.compiler java.desktop java.instrument java.logging java.management java.naming java.net.http "
    "java.prefs java.scripting java.security.jgss java.sql java.xml jdk.charsets jdk.crypto.ec jdk.dynalink "
    "jdk.localedata jdk.naming.dns jdk.unsupported jdk.zipfs"
).split()
# The certificates Windows trusts.
WINDOWS_MODULES = ["jdk.crypto.mscapi"]

# The options of the app that matter to an archive (crates/extension_runtime: SidecarLaunchConfig, JvmProfile).
APP_OPTIONS = ["-Xmx512m", "-XX:CompressedClassSpaceSize=256m", "-XX:+UseSerialGC", "-Dfile.encoding=UTF-8"]


# --- the JARs -------------------------------------------------------------------------------------


def pack(java: pathlib.Path, home: pathlib.Path) -> None:
    if (home / "lib/main.jar").is_file():
        print(f"{home} is packed already")
        return
    # Our own first: some of its classes take the place of a library's.
    jars = sorted((home / "lib").glob("*.jar"), key=lambda jar: (jar.name != "cs-sidecar.jar", jar.name.lower()))
    if not jars:
        raise SystemExit(f"no JARs in {home / 'lib'}")
    packed = home / "packed"
    shutil.rmtree(packed, ignore_errors=True)
    run([program(java, "java"), "-Xmx1g", "-classpath", os.pathsep.join(map(str, jars)), PACKER, packed])
    shutil.rmtree(home / "lib")
    for part in ("lib", "native"):
        shutil.rmtree(home / part, ignore_errors=True)
        (packed / part).rename(home / part)
    packed.rmdir()
    # java reads them from the folder it is started in, which is always the sidecar's.
    write_options(home, [f"-D{name}.path=native" for name in ("java.library", "org.sqlite.lib", "skiko.library")])
    for name, change in (("cs-sidecar", unix_script), ("cs-sidecar.bat", windows_script)):
        script = home / "bin" / name
        # As bytes: each keeps the line ends its system wants.
        script.write_bytes(change(script.read_bytes().decode("utf-8")).encode("utf-8"))
    print(f"{home}: {len(jars)} JARs packed into {', '.join(class_path(home).split(os.pathsep))}")


def write_options(home: pathlib.Path, options: list[str]) -> None:
    (home / OPTIONS).write_text("\n".join(options) + "\n", encoding="utf-8", newline="\n")


def unix_script(script: str) -> str:
    """Gradle's start script, told to start in the sidecar's folder with the packed JARs."""
    script = replaced(script, r"^CLASSPATH=.*$", "CLASSPATH=lib/main.jar:lib/ui.jar")
    script = replaced(script, r'^DEFAULT_JVM_OPTS=""$', f'DEFAULT_JVM_OPTS="@{OPTIONS}"')
    return replaced(script, r'^exec "\$JAVACMD" "\$@"$', 'cd "$APP_HOME" || exit\nexec "$JAVACMD" "$@"')


def windows_script(script: str) -> str:
    script = replaced(script, r"^set CLASSPATH=[^\r\n]*", r"set CLASSPATH=lib\main.jar;lib\ui.jar")
    script = replaced(script, r"^set DEFAULT_JVM_OPTS=(?=\r?$)", f"set DEFAULT_JVM_OPTS=@{OPTIONS}")
    return replaced(script, r'^(?="%JAVA_EXE%" )', 'pushd "%APP_HOME%"\r\n')


def replaced(text: str, pattern: str, new: str) -> str:
    changed, count = re.subn(pattern, lambda _: new, text, flags=re.MULTILINE)
    if count != 1:
        raise SystemExit(f"the start script Gradle writes is not as expected: {count} lines like {pattern}")
    return changed


# --- the runtime ----------------------------------------------------------------------------------


def jdk_places() -> list[pathlib.Path]:
    """Where a JDK is usually installed; JAVA_HOME is the caller's own choice and comes first."""
    chosen = [pathlib.Path(os.environ["JAVA_HOME"])] if os.environ.get("JAVA_HOME") else []
    if os.name == "nt":
        programs = pathlib.Path(os.environ.get("ProgramFiles", "C:/Program Files"))
        folders = [programs / name for name in ("Eclipse Adoptium", "Microsoft", "Java", "Zulu", "Amazon Corretto")]
    else:
        folders = [pathlib.Path("/usr/lib/jvm")]
    return chosen + [jdk for folder in folders if folder.is_dir() for jdk in sorted(folder.iterdir())]


def release_of(jdk: pathlib.Path) -> dict[str, str]:
    """What a Java folder says about itself: JAVA_VERSION, IMPLEMENTOR, JAVA_VERSION_DATE..."""
    file = jdk / "release"
    text = file.read_text(encoding="utf-8", errors="replace") if file.is_file() else ""
    return dict(re.findall(r'^(\w+)="([^"]*)"', text, re.MULTILINE))


def version_of(jdk: pathlib.Path) -> tuple[int, ...]:
    return tuple(int(part) for part in re.findall(r"\d+", release_of(jdk).get("JAVA_VERSION", "")))


def find_jdk(places: list[pathlib.Path]) -> pathlib.Path | None:
    """The newest JDK of the version we ship that can link a runtime."""
    able = [
        jdk
        for jdk in places
        if version_of(jdk)[:1] == (int(JAVA_VERSION),)
        and (jdk / "jmods/java.base.jmod").is_file()
        and program(jdk, "jlink").is_file()
    ]
    return max(able, key=version_of, default=None)


def program(java: pathlib.Path, name: str) -> pathlib.Path:
    return java / "bin" / (name + ".exe" if os.name == "nt" else name)


def link_runtime(jdk: pathlib.Path, target: pathlib.Path) -> None:
    if target.exists() and (not program(target, "java").is_file() or (target / "jmods").exists()):
        raise SystemExit(f"{target} is no runtime of an earlier build, so it is not replaced")
    modules = shipped_modules()
    shutil.rmtree(target, ignore_errors=True)
    options = ["--strip-java-debug-attributes", "--no-header-files", "--no-man-pages"]
    run([program(jdk, "jlink"), "--add-modules", ",".join(modules), *options, "--output", target])
    # Only for linking C programs to the JVM.
    (target / "lib/jvm.lib").unlink(missing_ok=True)
    says = release_of(jdk)
    print(f"Java runtime: linked from {jdk} ({says.get('IMPLEMENTOR')} {says.get('JAVA_VERSION')} of {says.get('JAVA_VERSION_DATE')})")
    strip_native_debug_data(target)


def strip_native_debug_data(runtime: pathlib.Path) -> None:
    """Takes the debug data out of the runtime's own programs and libraries, where it can; never stops a build.

    Not with jlink's --strip-native-debug-symbols: that one links no runtime at all without objcopy, and only
    JDKs for Linux know it.
    """
    files = [file for file in sorted(runtime.rglob("*")) if is_elf(file)]
    if not files:
        print("Java runtime: no ELF files (not Linux), so no native debug data to leave out")
        return
    strip = shutil.which("strip")
    if strip is None:
        print("Java runtime: 'strip' (binutils) is missing, so native debug data stays in; the package may be far bigger")
        return
    saved = sum(strip_file(strip, file) for file in files)
    print(f"Java runtime: {saved / 2**20:.1f} MiB of native debug data left out of {len(files)} files")


def is_elf(file: pathlib.Path) -> bool:
    if file.is_symlink() or not file.is_file():
        return False
    with file.open("rb") as content:
        return content.read(len(ELF_MAGIC)) == ELF_MAGIC


def strip_file(strip: str, file: pathlib.Path) -> int:
    """Gives the bytes saved. The file stays as it was when `strip` cannot do it."""
    stripped = file.with_name(file.name + ".stripped")
    before = file.stat().st_size
    try:
        # Debug data only: the JVM names the functions in its crash reports from the symbol table.
        run([strip, "--strip-debug", "-o", stripped, file])
        shutil.copymode(file, stripped)
        stripped.replace(file)
    except (SystemExit, OSError) as error:
        print(f"Java runtime: {file.name} keeps its native debug data: {error}")
    finally:
        stripped.unlink(missing_ok=True)
    return before - file.stat().st_size


def shipped_modules() -> list[str]:
    return MODULES + (WINDOWS_MODULES if os.name == "nt" else [])


def check_named_modules(jdk: pathlib.Path, home: pathlib.Path) -> None:
    """Everything of Java the sidecar's classes name must be in our list."""
    jars = sorted(path.name for path in (home / "lib").glob("*.jar"))
    options = ["--multi-release", JAVA_VERSION, "--ignore-missing-deps", "--print-module-deps", "--class-path", class_path(home)]
    named = run([program(jdk, "jdeps"), *options, *(f"lib/{jar}" for jar in jars)], cwd=home).split("\n")
    missing = modules_missing(named)
    if missing:
        raise SystemExit(f"the sidecar uses {', '.join(missing)}, which MODULES in {__file__} does not have")


def modules_missing(output: list[str]) -> list[str]:
    """What jdeps names in its last line and we do not ship; it warns in the lines above."""
    named = next(line for line in reversed(output) if line.strip())
    if "java.base" not in named:
        raise SystemExit(f"jdeps did not say what the sidecar uses: {named}")
    return sorted(set(named.strip().split(",")) - set(shipped_modules()))


def prove_runtime(jdk: pathlib.Path, runtime: pathlib.Path, home: pathlib.Path) -> None:
    with tempfile.TemporaryDirectory(prefix="runtime check ") as folder:
        keys = pathlib.Path(folder) / "keys.p12"
        key = ["-alias", "check", "-keyalg", "EC", "-groupname", "secp256r1", "-dname", "CN=localhost"]
        run([program(runtime, "keytool"), "-genkeypair", *key, "-keystore", keys, "-storepass", "changeit"])
        path = os.pathsep.join([class_path(home), folder])
        run([program(jdk, "javac"), "-proc:none", "-classpath", class_path(home), "-d", folder, RUNTIME_CHECK], cwd=home)
        options = [f"@{OPTIONS}", "-Djava.awt.headless=true"]
        run([program(runtime, "java"), *options, "-classpath", path, "RuntimeCheck", keys, folder], cwd=home)


# --- the archive ----------------------------------------------------------------------------------


def class_path(home: pathlib.Path) -> str:
    """Relative, like the app gives it: the archive then also fits in another folder."""
    jars = sorted(path.name for path in (home / "lib").glob("*.jar"))
    return os.pathsep.join(str(pathlib.PurePath("lib", name)) for name in jars)


def use_whole_seconds(files: list[pathlib.Path]) -> None:
    """The archive names the time of its JARs, and not every package keeps more than seconds of it."""
    for file in files:
        seconds = int(file.stat().st_mtime)
        os.utime(file, (seconds, seconds))


def missing_classes(output: str) -> int:
    return len(re.findall(r"Preload Warning: Cannot find", output))


def make_archive(java: pathlib.Path, home: pathlib.Path) -> None:
    if not (home / "lib/main.jar").is_file():
        raise SystemExit(f"{home} is not packed yet")
    use_whole_seconds([*(home / "lib").glob("*.jar"), java / "lib/modules"])
    (home / ARCHIVE).unlink(missing_ok=True)
    options = ["-Xshare:dump", f"-XX:SharedClassListFile={CLASS_LIST}", f"-XX:SharedArchiveFile={ARCHIVE}"]
    output = run([program(java, "java"), *options, *APP_OPTIONS, "-classpath", class_path(home)], cwd=home)
    # Java leaves it read-only, which the next update could not delete.
    (home / ARCHIVE).chmod(0o644)
    listed = sum(not line.startswith(("#", "@")) for line in CLASS_LIST.read_text(encoding="utf-8").splitlines())
    missing = missing_classes(output)
    if missing > listed * MOST_MISSING:
        raise SystemExit(f"{missing} of the {listed} classes in {CLASS_LIST} are gone; record it again (see --help)")
    options = (home / OPTIONS).read_text(encoding="utf-8").splitlines()
    use = f"-XX:SharedArchiveFile={ARCHIVE}"
    write_options(home, [option for option in options if option != use] + [use])
    prove_archive(java, home)
    size = (home / ARCHIVE).stat().st_size / 2**20
    print(f"class archive: {listed - missing} classes, {missing} of the list gone, {size:.1f} MiB; proved in another folder")


def prove_archive(java: pathlib.Path, home: pathlib.Path) -> None:
    with tempfile.TemporaryDirectory(prefix="class archive ") as folder:
        copy = pathlib.Path(folder) / "another place"
        shutil.copytree(home, copy)
        _, log = visit(java, copy, ["-Xshare:on"])
        if "class archive" in log:
            raise SystemExit(f"the program says that it does not use the archive:\n{log}")
        os.utime(copy / "lib/main.jar", (0, 0))
        _, log = visit(java, copy, [])
        if "class archive" not in log:
            raise SystemExit(f"beside a changed JAR the program does not say that the archive is unused:\n{log}")


Ask = Callable[..., Any]


def visit(java: pathlib.Path, home: pathlib.Path, options: list[str], talk: Callable[[Ask, pathlib.Path], Any] | None = None) -> tuple[Any, str]:
    """Starts the sidecar as the app does and has it answer; gives what `talk` made of its answers, and its log."""
    with tempfile.TemporaryDirectory(prefix="sidecar data ") as data, tempfile.TemporaryFile() as log:
        plugins, own = pathlib.Path(data) / "extensions", pathlib.Path(data) / "sidecar"
        plugins.mkdir()
        own.mkdir()
        command = [program(java, "java"), f"@{OPTIONS}", *APP_OPTIONS, f"-Dcloudstream.data.dir={own}"]
        command += ["-Djava.util.prefs.PreferencesFactory=sidecar.NoOpPreferencesFactory", *options, "-classpath", class_path(home), MAIN_CLASS]
        failure = result = None
        # Leaving it closes the sidecar's input, with which it ends.
        with subprocess.Popen(list(map(str, command)), cwd=home, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log) as child:

            def ask(method: str, **params: Any) -> Any:
                return answer_of(child, method, params)

            try:
                if ask("ping") != "pong":
                    failure = "no answer to ping"
                elif talk:
                    result = talk(ask, plugins)
            except (ValueError, OSError) as error:
                failure = str(error)
        log.seek(0)
        text = log.read().decode("utf-8", errors="replace")
        if failure:
            raise SystemExit(f"the sidecar did not do what was asked: {failure}\n{text[-3000:]}")
        return result, text


def answer_of(child: subprocess.Popen, method: str, params: dict) -> Any:
    child.stdin.write((json.dumps({"id": 1, "method": method, "params": params}) + "\n").encode())
    child.stdin.flush()
    for line in child.stdout:
        # What Java itself prints comes the same way.
        if line.startswith(b"{"):
            reply = json.loads(line)
            if "error" in reply:
                raise ValueError(f"{method}: {reply['error']}")
            return reply["result"]
    raise ValueError(f"{method}: the process ended")


# --- the list -------------------------------------------------------------------------------------


def record_list(java: pathlib.Path, home: pathlib.Path, plugin: str, provider: str, query: str) -> None:
    def talk(ask: Ask, plugins: pathlib.Path) -> None:
        ask("load_extension", path=shutil.copy(plugin, plugins), trusted=False)
        # A site without a hit fails here, and the list stays as it is: most of it would be missing.
        found = ask("search", provider=provider, query=query, page=1)["items"][0]
        episode = ask("load", provider=provider, url=found["url"])["episodes"][0]
        search = ask("start_link_search", provider=provider, data=episode["data"])
        while not ask("poll_link_search", id=search, fromLink=0, fromSubtitle=0, waitMs=1000)["done"]:
            pass

    with tempfile.TemporaryDirectory(prefix="class list ") as folder:
        recorded = pathlib.Path(folder) / "recorded.txt"
        visit(java, home, ["-Xshare:off", f"-XX:DumpLoadedClassList={recorded}"], talk)
        write_list(recorded.read_text(encoding="utf-8").splitlines(), program_classes(home))


def program_classes(home: pathlib.Path) -> set[str]:
    with zipfile.ZipFile(home / "lib/main.jar") as jar:
        return {name.removesuffix(".class") for name in jar.namelist() if name.endswith(".class")}


def shipped_lines(recorded: list[str], own: set[str]) -> list[str]:
    """The recorded classes of Java and of main.jar; not the plugin's, nor those made while running."""
    kept = set()
    for line in recorded:
        if line.startswith("@lambda-form-invoker"):
            kept.add(line)
            continue
        name = line.split(" ")[1] if line.startswith("@lambda-proxy") else line.split(" ")[0]
        is_java = name.startswith(("java/", "javax/", "jdk/", "sun/", "com/sun/"))
        if name in own or is_java and "source:" not in line:
            kept.add(re.sub(r" id: \d+.*$", "", line))
    return sorted(kept)


def write_list(recorded: list[str], own: set[str]) -> None:
    lines = shipped_lines(recorded, own)
    head = "# The classes every plugin's process loads, for the class archive. Made by scripts/sidecar_runtime.py record."
    CLASS_LIST.write_text("\n".join([head, *lines]) + "\n", encoding="utf-8", newline="\n")
    print(f"{CLASS_LIST}: {len(lines)} lines")


def run(command: list, cwd: pathlib.Path | None = None) -> str:
    done = subprocess.run(list(map(str, command)), cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False)
    output = done.stdout.decode("utf-8", errors="replace")
    if done.returncode != 0:
        raise SystemExit(f"{command[0]} failed ({done.returncode}):\n{output[-3000:]}")
    return output


def main(arguments: list[str]) -> int:
    match arguments:
        case ["pack", java, home]:
            pack(pathlib.Path(java).resolve(), pathlib.Path(home).resolve())
        case ["java", home, target, *chosen] if len(chosen) <= 1:
            jdk = find_jdk([pathlib.Path(chosen[0])] if chosen else jdk_places())
            if jdk is None:
                print(f"no JDK {JAVA_VERSION} with jlink and its jmods folder on this PC", file=sys.stderr)
                return NO_JDK
            sidecar, runtime = pathlib.Path(home).resolve(), pathlib.Path(target).resolve()
            check_named_modules(jdk, sidecar)
            link_runtime(jdk, runtime)
            prove_runtime(jdk, runtime, sidecar)
        case ["archive", java, home]:
            make_archive(pathlib.Path(java).resolve(), pathlib.Path(home).resolve())
        case ["record", java, home, plugin, provider, query]:
            record_list(pathlib.Path(java).resolve(), pathlib.Path(home).resolve(), plugin, provider, query)
        case _:
            raise SystemExit(__doc__)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
