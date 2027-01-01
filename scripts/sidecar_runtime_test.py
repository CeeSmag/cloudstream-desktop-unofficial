"""Tests for scripts/sidecar_runtime.py (packed JARs, Java runtime and class archive of the sidecar)."""

import io
import os
import re
import shutil
import sys
import tempfile
import unittest
import zipfile
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

import sidecar_runtime

UNIX_SCRIPT = """#!/bin/sh
APP_HOME=$( cd -P "${APP_HOME:-./}.." > /dev/null && printf '%s\\n' "$PWD" ) || exit
CLASSPATH=$APP_HOME/lib/cs-sidecar.jar:$APP_HOME/lib/plugin-runtime.jar
    CLASSPATH=$( cygpath --path --mixed "$CLASSPATH" )
DEFAULT_JVM_OPTS=""
        -classpath "$CLASSPATH" \\
exec "$JAVACMD" "$@"
"""
WINDOWS_SCRIPT = (
    "set APP_HOME=%DIRNAME%..\r\n"
    "set DEFAULT_JVM_OPTS=\r\n"
    'if exist "%JAVA_EXE%" goto execute\r\n'
    "set CLASSPATH=%APP_HOME%\\lib\\cs-sidecar.jar;%APP_HOME%\\lib\\plugin-runtime.jar\r\n"
    '"%JAVA_EXE%" %DEFAULT_JVM_OPTS% %JAVA_OPTS% %CS_SIDECAR_OPTS%  -classpath "%CLASSPATH%" sidecar.SidecarMainKt %*\r\n'
    ":end\r\n"
)


def make_jdk(folder: Path, version: str, can_link: bool = True) -> Path:
    (folder / "bin").mkdir(parents=True)
    (folder / "release").write_text(f'IMPLEMENTOR="Example"\nJAVA_VERSION="{version}"\n', encoding="utf-8")
    if can_link:
        (folder / "jmods").mkdir()
        (folder / "jmods/java.base.jmod").touch()
        sidecar_runtime.program(folder, "jlink").touch()
    return folder


class StartScriptTests(unittest.TestCase):
    def test_both_start_in_the_folder_with_the_packed_jars(self) -> None:
        unix = sidecar_runtime.unix_script(UNIX_SCRIPT)
        self.assertIn("\nCLASSPATH=lib/main.jar:lib/ui.jar\n", unix)
        self.assertIn('\nDEFAULT_JVM_OPTS="@java.options"\n', unix)
        self.assertTrue(unix.endswith('cd "$APP_HOME" || exit\nexec "$JAVACMD" "$@"\n'))
        self.assertIn('CLASSPATH=$( cygpath --path --mixed "$CLASSPATH" )', unix)

        windows = sidecar_runtime.windows_script(WINDOWS_SCRIPT)
        self.assertIn("\r\nset CLASSPATH=lib\\main.jar;lib\\ui.jar\r\npushd \"%APP_HOME%\"\r\n\"%JAVA_EXE%\" ", windows)
        self.assertIn("\r\nset DEFAULT_JVM_OPTS=@java.options\r\n", windows)
        self.assertNotRegex(windows, r"[^\r]\n")

    def test_a_script_that_is_written_another_way_stops_the_build(self) -> None:
        with self.assertRaisesRegex(SystemExit, "not as expected"):
            sidecar_runtime.unix_script(UNIX_SCRIPT.replace("exec ", "exec -a sidecar "))
        with self.assertRaisesRegex(SystemExit, "not as expected"):
            sidecar_runtime.windows_script(sidecar_runtime.windows_script(WINDOWS_SCRIPT))


class PackTests(unittest.TestCase):
    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.home = Path(folder.name) / "home"
        (self.home / "lib").mkdir(parents=True)
        (self.home / "bin").mkdir()
        for name in ("b.jar", "A.jar"):
            (self.home / "lib" / name).write_bytes(b"library")
        (self.home / "bin/cs-sidecar").write_bytes(UNIX_SCRIPT.encode())
        (self.home / "bin/cs-sidecar.bat").write_bytes(WINDOWS_SCRIPT.encode())

    def pack(self) -> list[str]:
        """Packs with a stand-in for the packer; gives the class path it got."""
        class_paths = []

        def packer(command: list) -> str:
            class_paths.append(command[command.index("-classpath") + 1])
            for name in ("lib/main.jar", "lib/ui.jar", "native/some.dll"):
                file = Path(command[-1]) / name
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_bytes(b"packed")
            return ""

        with mock.patch.object(sidecar_runtime, "run", packer), redirect_stdout(io.StringIO()):
            sidecar_runtime.pack(Path("java"), self.home)
        return class_paths

    def test_the_packed_jars_take_the_place_of_the_libraries(self) -> None:
        [class_path] = self.pack()

        self.assertEqual([Path(jar).name for jar in class_path.split(os.pathsep)], ["A.jar", "b.jar"])
        files = sorted(path.relative_to(self.home).as_posix() for path in self.home.rglob("*") if path.is_file())
        expected = ["bin/cs-sidecar", "bin/cs-sidecar.bat", "java.options", "lib/main.jar", "lib/ui.jar", "native/some.dll"]
        self.assertEqual(files, expected)
        self.assertIn("-Djava.library.path=native", (self.home / "java.options").read_text(encoding="utf-8"))
        self.assertIn(b"CLASSPATH=lib/main.jar:lib/ui.jar", (self.home / "bin/cs-sidecar").read_bytes())

    def test_a_packed_sidecar_is_left_alone(self) -> None:
        self.pack()
        self.assertEqual(self.pack(), [])


class RuntimeTests(unittest.TestCase):
    def test_the_newest_jdk_of_our_version_that_can_link_is_taken(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            make_jdk(root / "a", "21.0.9")
            newest = make_jdk(root / "b", "21.0.10")
            make_jdk(root / "c", "21.0.11", can_link=False)
            make_jdk(root / "d", "24.0.1")
            (root / "e").mkdir()

            self.assertEqual(sidecar_runtime.find_jdk(sorted(root.iterdir())), newest)
            self.assertIsNone(sidecar_runtime.find_jdk([root / "c", root / "d", root / "e"]))

    def test_no_jdk_has_an_exit_code_of_its_own(self) -> None:
        with tempfile.TemporaryDirectory() as folder, mock.patch("sys.stderr", io.StringIO()) as said:
            code = sidecar_runtime.main(["java", folder, str(Path(folder) / "runtime"), folder])
        self.assertEqual(code, sidecar_runtime.NO_JDK)
        self.assertIn("jmods", said.getvalue())


    def test_only_a_linked_runtime_is_replaced(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            jdk = make_jdk(Path(folder) / "jdk", "21.0.9")
            sidecar_runtime.program(jdk, "java").touch()
            for target in (jdk, Path(folder)):
                with self.subTest(target), self.assertRaisesRegex(SystemExit, "not replaced"):
                    sidecar_runtime.link_runtime(jdk, target)
            self.assertTrue((jdk / "release").is_file())

    def test_a_part_of_java_that_is_not_shipped_is_named(self) -> None:
        warned = ["Warning: split package: org.example lib/main.jar", "java.base,java.sql,jdk.httpserver", ""]
        self.assertEqual(sidecar_runtime.modules_missing(warned), ["jdk.httpserver"])
        with self.assertRaisesRegex(SystemExit, "did not say"):
            sidecar_runtime.modules_missing(["Error: lib/main.jar is not readable", ""])


class NativeDebugDataTests(unittest.TestCase):
    """What `java` does with the native files of the JDK it links from."""

    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.jdk = make_jdk(self.root / "jdk", "21.0.9")
        self.runtime = self.root / "runtime"
        self.library = self.runtime / "lib/server/libjvm.so"

    def link(self, native: bytes, strip: str | None = "strip", strip_works: bool = True) -> tuple[list[list[str]], str]:
        """Links with stand-ins for jlink and strip; gives the calls of strip and what was said."""
        calls = []

        def program(command: list) -> str:
            if "--output" in command:
                self.make_runtime(Path(command[-1]), native)
                return ""
            calls.append(list(map(str, command)))
            stripped = Path(command[command.index("-o") + 1])
            stripped.write_bytes(native[:8])
            if not strip_works:
                raise SystemExit("strip failed (1)")
            return ""

        said = io.StringIO()
        with mock.patch.object(sidecar_runtime, "run", program), mock.patch("shutil.which", return_value=strip), redirect_stdout(said):
            sidecar_runtime.link_runtime(self.jdk, self.runtime)
        self.assertEqual(list(self.runtime.rglob("*.stripped")), [])
        return calls, said.getvalue()

    def make_runtime(self, folder: Path, native: bytes) -> None:
        for name, content in (("lib/server/libjvm.so", native), ("bin/java", native), ("lib/modules", b"classes")):
            file = folder / name
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_bytes(content)
        # Windows finds it under another name.
        sidecar_runtime.program(folder, "java").write_bytes(native)

    def test_debug_data_is_left_out_and_the_symbol_table_stays(self) -> None:
        calls, said = self.link(b"\x7fELF" + b"debug data" * 100)

        self.assertEqual(self.library.stat().st_size, 8)
        self.assertEqual((self.runtime / "lib/modules").read_bytes(), b"classes")
        self.assertEqual({call[1] for call in calls}, {"--strip-debug"})
        self.assertIn("MiB of native debug data left out", said)

    def test_a_big_runtime_of_an_earlier_build_is_not_kept(self) -> None:
        self.make_runtime(self.runtime, b"\x7fELF" + b"earlier" * 1000)
        self.link(b"\x7fELF" + b"debug data" * 100)
        self.assertEqual(self.library.stat().st_size, 8)

    def test_without_strip_the_runtime_is_linked_all_the_same(self) -> None:
        native = b"\x7fELF" + b"debug data" * 100
        calls, said = self.link(native, strip=None)
        self.assertEqual((calls, self.library.read_bytes()), ([], native))
        self.assertIn("'strip' (binutils) is missing", said)

    def test_a_file_that_cannot_be_stripped_stays_as_it_is(self) -> None:
        native = b"\x7fELF" + b"debug data" * 100
        _, said = self.link(native, strip_works=False)
        self.assertEqual(self.library.read_bytes(), native)
        self.assertIn("libjvm.so keeps its native debug data: strip failed", said)

    def test_files_of_windows_are_left_alone(self) -> None:
        native = b"MZ" + b"program" * 100
        calls, said = self.link(native)
        self.assertEqual((calls, self.library.read_bytes()), ([], native))
        self.assertIn("no ELF files", said)

    @unittest.skipUnless(sys.platform == "linux" and shutil.which("cc") and shutil.which("strip"), "needs cc and strip on Linux")
    def test_the_real_strip_keeps_function_names_and_the_right_to_run(self) -> None:
        source, built = self.root / "program.c", self.root / "program"
        source.write_text("static __attribute__((noinline)) int named_only_in_symtab(int n) { return n * 3; }\n"
                          "int main(int count, char **all) { (void)all; return named_only_in_symtab(count) - 3; }\n", encoding="utf-8")
        sidecar_runtime.run(["cc", "-g", "-O0", "-o", built, source])
        self.assertIn(b".debug_info", built.read_bytes())

        with redirect_stdout(io.StringIO()):
            sidecar_runtime.strip_native_debug_data(self.root)

        content = built.read_bytes()
        self.assertNotIn(b".debug_info", content)
        self.assertIn(b"named_only_in_symtab", content)
        sidecar_runtime.run([built])


class ClassListTests(unittest.TestCase):
    def test_only_what_ships_is_kept(self) -> None:
        recorded = [
            "# head",
            "java/lang/Object id: 0",
            "java/util/HashMap id: 12",
            "sidecar/CallRunner id: 700",
            "com/example/plugin/Provider id: 900 super: 1 source: C:/data/cache/Plugin-jvm.jar",
            "jdk/proxy1/$Proxy1 id: 901 super: 1 source: __JVM_LookupDefineClass__",
            "@lambda-proxy sidecar/CallRunner invoke ()Lkotlin/Function0;",
            "@lambda-proxy com/example/plugin/Provider invoke ()Lkotlin/Function0;",
            "@lambda-form-invoker [LF_RESOLVE] java.lang.invoke.DirectMethodHandle$Holder invokeStatic L_L",
        ]
        self.assertEqual(
            sidecar_runtime.shipped_lines(recorded, {"sidecar/CallRunner"}),
            [
                "@lambda-form-invoker [LF_RESOLVE] java.lang.invoke.DirectMethodHandle$Holder invokeStatic L_L",
                "@lambda-proxy sidecar/CallRunner invoke ()Lkotlin/Function0;",
                "java/lang/Object",
                "java/util/HashMap",
                "sidecar/CallRunner",
            ],
        )

    def test_the_list_in_the_repository_names_no_class_of_a_plugin(self) -> None:
        lines = sidecar_runtime.CLASS_LIST.read_text(encoding="utf-8").splitlines()
        own = re.compile(r"(@lambda-(proxy|form-invoker) )?(\[LF_|\[SPECIES|\[?[\w$]+/|\[?java)")
        self.assertGreater(len(lines), 3000)
        self.assertEqual([line for line in lines[1:] if " id: " in line or "source:" in line or not own.match(line)], [])


class ArchiveTests(unittest.TestCase):
    def test_a_sidecar_with_loose_libraries_gets_no_archive(self) -> None:
        with tempfile.TemporaryDirectory() as folder, self.assertRaisesRegex(SystemExit, "not packed"):
            sidecar_runtime.make_archive(Path("java"), Path(folder))

    def test_file_times_lose_what_a_package_cannot_keep(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            jar = Path(folder) / "main.jar"
            jar.touch()
            os.utime(jar, ns=(10**18 + 123_456_789, 10**18 + 123_456_789))
            sidecar_runtime.use_whole_seconds([jar])
            self.assertEqual(jar.stat().st_mtime_ns, 10**18)

    def test_classes_that_are_gone_are_counted(self) -> None:
        output = "[1s][warning][cds] Preload Warning: Cannot find a/B\nLoading classes\n[2s][warning][cds] Preload Warning: Cannot find c/D\n"
        self.assertEqual(sidecar_runtime.missing_classes(output), 2)


@unittest.skipUnless(os.environ.get("CS_TEST_PACKED_SIDECAR"), "needs a packed sidecar with its archive, its runtime and another Java 21")
class UnfittingArchiveTests(unittest.TestCase):
    """The real sidecar answers whatever became of its class archive, and says when it goes without."""

    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory(prefix="class archive ", ignore_cleanup_errors=True)
        self.addCleanup(folder.cleanup)
        self.java, self.other_java = (Path(os.environ[name]) for name in ("CS_TEST_SIDECAR_JAVA", "CS_TEST_OTHER_JAVA"))
        self.home = Path(folder.name) / "another place"
        shutil.copytree(os.environ["CS_TEST_PACKED_SIDECAR"], self.home)

    def is_used(self, java: Path, *options: str) -> bool:
        _, log = sidecar_runtime.visit(java, self.home, list(options))
        self.assertIn("ready", log)
        return "class archive" not in log

    def test_another_place_that_cannot_be_written_to(self) -> None:
        files = [path for path in self.home.rglob("*") if path.is_file()]
        for file in files:
            file.chmod(0o444)
        try:
            self.assertTrue(self.is_used(self.java, "-Xshare:on"))
        finally:
            for file in files:
                file.chmod(0o644)

    def test_another_java(self) -> None:
        self.assertFalse(self.is_used(self.other_java))

    def test_another_library(self) -> None:
        with zipfile.ZipFile(self.home / "lib/ui.jar", "a") as jar:
            jar.writestr("added.txt", "added")
        self.assertFalse(self.is_used(self.java))

    def test_a_damaged_or_missing_archive(self) -> None:
        archive = self.home / sidecar_runtime.ARCHIVE
        whole = archive.read_bytes()
        for rest in (whole[: len(whole) // 2], whole[:100], b""):
            archive.write_bytes(rest)
            self.assertFalse(self.is_used(self.java), f"{len(rest)} bytes left")
        archive.unlink()
        self.assertFalse(self.is_used(self.java))


if __name__ == "__main__":
    unittest.main()
