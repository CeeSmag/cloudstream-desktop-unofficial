package com.lagradost.runtime.testsupport

import com.lagradost.runtime.security.PluginSecurityPolicy
import org.objectweb.asm.ClassReader
import org.objectweb.asm.tree.ClassNode
import java.net.URI
import java.nio.file.FileSystems
import java.nio.file.Files

/** The JDK that runs the tests, as far as untrusted plugins may name it: what the tables are held against. */
object OpenJdk {
    val classes: List<ClassNode> by lazy {
        Files.walk(FileSystems.getFileSystem(URI("jrt:/")).getPath("/modules")).use { files ->
            files.filter { file ->
                val name = if (file.nameCount > 2) file.subpath(2, file.nameCount).toString() else ""
                name.startsWith("java") && name.endsWith(".class") && PluginSecurityPolicy.isClassAllowed(name.removeSuffix(".class").replace('/', '.'))
            }.map { file -> ClassNode().also { ClassReader(Files.readAllBytes(file)).accept(it, ClassReader.SKIP_DEBUG) } }.toList()
        }
    }
}
