package com.lagradost.runtime.security

import com.lagradost.runtime.loader.CompatPluginClassLoader
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRule.Redirect
import org.objectweb.asm.Type
import java.lang.reflect.Constructor
import java.lang.reflect.Executable
import java.lang.reflect.Member

/**
 * What keeps a plugin's file access in its own folder, as tables. A `File` only describes a place and
 * can come from anywhere (`parentFile`, a library), so it is judged where it is used:
 *
 * - the methods of `java.io.File` that touch the disk go to stand-ins ([redirects]);
 * - what a call hands out of the plugin, to the JDK or a library, is checked first ([checksFor]).
 *
 * `FileRulesTest` holds both against the JDK, so a newer one with another way in fails there.
 * Stateless and immutable.
 */
internal object FileRules {

    const val STUB = "com/lagradost/runtime/loader/stubs/FileAccessStub"

    private const val FILE = "java/io/File"
    private const val FILES_KT = "kotlin/io/FilesKt"
    private const val CONTEXT = "android/content/Context"
    private const val TEXT = "Ljava/lang/String;"
    private const val L_FILE = "Ljava/io/File;"
    private const val L_PATH = "Ljava/nio/file/Path;"

    /** The static method of [STUB] an argument goes through on its way out. */
    enum class Check(val function: String, val type: String) {
        /** The forms that were always checked, for trusted plugins as well. */
        PATH("checkPath", TEXT),
        FILE("checkFile", L_FILE),

        /** These leave trusted plugins alone. */
        UNTRUSTED_PATH("guardPath", TEXT),
        UNTRUSTED_FILE("guardFile", L_FILE),
        UNTRUSTED_FILES("guardFiles", "[$L_FILE"),
        UNTRUSTED_NIO("guardNioPath", L_PATH),
        ;

        val descriptor get() = "($type)$type"
    }

    /** They make one checked path of what a `File` is made with. */
    val CHILD_CHECKS = listOf("($TEXT$TEXT)$TEXT", "($L_FILE$TEXT)$TEXT").map { MemberRef(STUB, "checkChild", it) } +
        MemberRef(STUB, "checkUri", "(Ljava/net/URI;)$TEXT")

    /** Asked about the disk; for a place outside the answer is that nothing is there. */
    private val ON_DISK = listOf(
        "exists()Z", "isFile()Z", "isDirectory()Z", "isHidden()Z", "canRead()Z", "canWrite()Z", "canExecute()Z",
        "length()J", "lastModified()J", "getTotalSpace()J", "getFreeSpace()J", "getUsableSpace()J",
        "delete()Z", "deleteOnExit()V", "mkdir()Z", "mkdirs()Z", "createNewFile()Z", "renameTo($L_FILE)Z", "toPath()$L_PATH",
        "list()[$TEXT", "list(Ljava/io/FilenameFilter;)[$TEXT",
        "listFiles()[$L_FILE", "listFiles(Ljava/io/FilenameFilter;)[$L_FILE", "listFiles(Ljava/io/FileFilter;)[$L_FILE",
        "setLastModified(J)Z", "setReadOnly()Z", "setReadable(Z)Z", "setReadable(ZZ)Z", "setWritable(Z)Z", "setWritable(ZZ)Z",
        "setExecutable(Z)Z", "setExecutable(ZZ)Z",
    )

    /** Of `java.io.File`: they tell about the path itself, or give another one that is judged when used. */
    val DESCRIBING = setOf(
        "getName", "getParent", "getParentFile", "getPath", "isAbsolute", "getAbsolutePath", "getAbsoluteFile", "getCanonicalPath",
        "getCanonicalFile", "toURL", "toURI", "compareTo", "equals", "hashCode", "toString",
    )

    /** Kotlin's helpers that only work with the path. */
    private val DESCRIBING_KOTLIN = setOf(
        "getExtension", "getNameWithoutExtension", "getInvariantSeparatorsPath", "toRelativeString", "relativeTo", "relativeToOrNull",
        "relativeToOrSelf", "startsWith", "endsWith", "normalize", "resolve", "resolveSibling", "isRooted",
    )

    /** Classes whose constructors open the file a text names. */
    private val OPENED_BY_TEXT = setOf(
        "java/io/FileInputStream", "java/io/FileOutputStream", "java/io/FileReader", "java/io/FileWriter", "java/io/RandomAccessFile",
        "java/io/PrintStream", "java/util/Formatter", "java/util/zip/ZipFile",
    )

    private val ALWAYS_CHECKED = OPENED_BY_TEXT.take(5).toSet()
    private val ALWAYS_CHECKED_FORMS = setOf("($TEXT)V", "($L_FILE)V", "($TEXT$TEXT)V", "($L_FILE$TEXT)V", "(${TEXT}Z)V", "(${L_FILE}Z)V")

    /** Calls that get a stand-in, for [CallRewrites]. */
    fun redirects(): Map<MemberRef, Redirect> = LinkedHashMap<MemberRef, Redirect>().apply {
        for (member in ON_DISK) onInstance(FILE, member.substringBefore('('), "(" + member.substringAfter('('))
        onInstance(CONTEXT, "getDir", "(${TEXT}I)$L_FILE")
        onInstance(CONTEXT, "getExternalFilesDir", "($TEXT)$L_FILE")
        onClass(FILE, "listRoots", "()[$L_FILE")
        onClass(FILE, "createTempFile", "($TEXT$TEXT)$L_FILE")
        for (owner in listOf(FILE, FILES_KT)) onClass(owner, "createTempFile", "($TEXT$TEXT$L_FILE)$L_FILE")
        onClass(FILES_KT, "createTempDir", "($TEXT$TEXT$L_FILE)$L_FILE")
        for (name in listOf("createTempFile", "createTempDir")) {
            onClass(FILES_KT, "$name\$default", "($TEXT$TEXT${L_FILE}ILjava/lang/Object;)$L_FILE", "${name}OrDefault")
        }
        onClass("java/nio/file/Paths", "get", "($TEXT[$TEXT)$L_PATH", "getPath")
        onClass("java/nio/file/Paths", "get", "(Ljava/net/URI;)$L_PATH", "getPath")
    }

    /**
     * The check of each argument of a call of [ref] that leaves the plugin; `null` for arguments that
     * need none, and an empty list when no argument does.
     */
    fun checksFor(ref: MemberRef): List<Check?> {
        val named = ref.name == "<init>" && ref.owner in OPENED_BY_TEXT && ref.descriptor.startsWith("($TEXT")
        if (!named && L_FILE !in ref.descriptor && L_PATH !in ref.descriptor) return emptyList()
        if (ref.owner == FILES_KT && ref.name.removeSuffix("\$default") in DESCRIBING_KOTLIN || ref.owner == FILE) return emptyList()
        val isForEveryone = ref.owner in ALWAYS_CHECKED && ref.descriptor in ALWAYS_CHECKED_FORMS
        val checks = Type.getArgumentTypes(ref.descriptor).mapIndexed { index, type ->
            when (type.descriptor) {
                TEXT -> if (!named || index != 0) null else if (isForEveryone) Check.PATH else Check.UNTRUSTED_PATH
                L_FILE -> if (isForEveryone) Check.FILE else Check.UNTRUSTED_FILE
                "[$L_FILE" -> Check.UNTRUSTED_FILES
                L_PATH -> Check.UNTRUSTED_NIO
                else -> null
            }
        }
        return if (checks.any { it != null }) checks else emptyList()
    }

    /** Reflection has no such check, so a member of the program that is handed a file or a path is closed there. */
    fun isHandedAFile(member: Member): Boolean {
        if (member !is Executable || member.parameterCount == 0 || member.declaringClass.classLoader is CompatPluginClassLoader) return false
        val descriptor = member.parameterTypes.joinToString("", "(", ")V") { Type.getDescriptor(it) }
        val name = if (member is Constructor<*>) "<init>" else member.name
        return checksFor(MemberRef(Type.getInternalName(member.declaringClass), name, descriptor)).isNotEmpty()
    }

    private fun MutableMap<MemberRef, Redirect>.onInstance(owner: String, name: String, descriptor: String) {
        put(MemberRef(owner, name, descriptor), Redirect(STUB, name, descriptor.replaceFirst("(", "(L$owner;"), instance = true))
    }

    private fun MutableMap<MemberRef, Redirect>.onClass(owner: String, name: String, descriptor: String, standIn: String = name) {
        put(MemberRef(owner, name, descriptor), Redirect(STUB, standIn, descriptor, instance = false))
    }
}
