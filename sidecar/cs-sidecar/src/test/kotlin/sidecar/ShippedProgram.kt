package sidecar

import java.io.File

/**
 * What the program is shipped with: its own classes and every library, in the order of its class path.
 * The build file writes it down (`tests.program`). The class path of the tests is another one: Gradle, JUnit
 * and the tests themselves are on it as well.
 */
internal object ShippedProgram {
    val classPath: List<File> by lazy {
        val list = checkNotNull(System.getProperty("tests.program")) { "`tests.program` has to name the file with the program's class path" }
        File(list).readText().split(File.pathSeparator).map(::File).filter(File::exists)
    }
}
