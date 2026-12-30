package com.lagradost.runtime.library

/**
 * A guard at the start of a method: `LibraryCallGuard.[guard]` gets the argument numbered [argument],
 * or the object itself for [THIS]. [method] is its name and descriptor.
 */
internal class EntryGuard(val method: String, val argument: Int, val guard: String)

private const val THIS = LibraryWeaver.THIS

/**
 * A library class that gets guards: at the start of methods ([entries]), and before each reflective
 * call in it unless [isGuardedByCall] is `false`. A method named [ownCalls] calls only what the library
 * itself has chosen, and is left alone. For a class that has a [rule] of its own the guards of its calls
 * are `LibraryCallGuard.check` + [rule] and `checkName` + [rule].
 */
internal class GuardedClass(
    val name: String,
    vararg val entries: EntryGuard,
    val isGuardedByCall: Boolean = true,
    val ownCalls: String? = null,
    val rule: String = "",
)

internal class GuardedPackage(val name: String, val classes: List<GuardedClass>)

private fun guarded(vararg names: String) = names.map { GuardedClass(it) }

/**
 * Rhino, the script engine. Scripts see Java objects through `JavaMembers`, and everything they call
 * goes through `MemberBox`; both ask the common rule, so a script may use what the plugin handed it
 * (its own objects, texts, lists, maps) but not what the plugin itself could not.
 *
 * `Kit` and `TypeInfo` find classes by name, for scripts and for Rhino itself, whose compiler is closed
 * to plugins; so they ask by a rule that knows the two apart. The compiler makes a class of any bytes it
 * is given, by way of an interface that is open, and asks who gives them.
 */
private val SCRIPTS = GuardedPackage(
    "org.mozilla.javascript",
    guarded(
        "MemberBox", "ScriptableObject", "FunctionObject", "Delegator", "FieldAndMethods", "NativeJavaObject",
        "Context", "JavaToJSONConverters",
    ) + listOf(
        GuardedClass("JavaMembers", EntryGuard("<init>(Lorg/mozilla/javascript/Scriptable;Ljava/lang/Class;Z)V", 1, "checkMembers")),
        // Makes its adapter by reflection too; what matters is what the adapter is built on.
        GuardedClass(
            "JavaAdapter",
            EntryGuard(ADAPTER, 1, "checkMembers"),
            EntryGuard(ADAPTER, 2, "checkParents"),
            isGuardedByCall = false,
        ),
        GuardedClass("Kit", rule = OF_SCRIPTS),
    ),
)

private const val OF_SCRIPTS = "OfScripts"

private val SCRIPT_COMPILER = listOf(
    GuardedPackage("org.mozilla.classfile", listOf(GuardedClass("TypeInfo", rule = OF_SCRIPTS))),
    GuardedPackage(
        "org.mozilla.javascript.optimizer",
        listOf(
            GuardedClass(
                "Codegen",
                EntryGuard("createScriptObject(Ljava/lang/Object;Ljava/lang/Object;)Lorg/mozilla/javascript/Script;", 0, "checkCompiled"),
                EntryGuard(COMPILED_FUNCTION, 2, "checkCompiled"),
                isGuardedByCall = false,
            ),
        ),
    ),
)

private const val COMPILED_FUNCTION =
    "createFunctionObject(Lorg/mozilla/javascript/Context;Lorg/mozilla/javascript/Scriptable;Ljava/lang/Object;Ljava/lang/Object;)" +
        "Lorg/mozilla/javascript/Function;"

private const val ADAPTER =
    "getAdapterClass(Lorg/mozilla/javascript/Scriptable;Ljava/lang/Class;[Ljava/lang/Class;Lorg/mozilla/javascript/Scriptable;)Ljava/lang/Class;"

/**
 * Jackson. Whatever builds or fills an object ends in one of these: annotations and mix-ins on a
 * type, default typing, creators, builders and handlers alike. `TypeFactory` is where the name of a
 * class in the data becomes a class.
 */
private val JACKSON = listOf(
    GuardedPackage(
        "com.fasterxml.jackson.core",
        listOf(GuardedClass("TokenStreamFactory", EntryGuard("_optimizedStreamFromURL(Ljava/net/URL;)Ljava/io/InputStream;", 0, "checkAddress"))),
    ),
    GuardedPackage(
        "com.fasterxml.jackson.databind",
        listOf(GuardedClass("ObjectReader", EntryGuard("_inputStream(Ljava/net/URL;)Ljava/io/InputStream;", 0, "checkAddress"))),
    ),
    GuardedPackage(
        "com.fasterxml.jackson.databind.type",
        listOf(GuardedClass("TypeFactory", EntryGuard("findClass(Ljava/lang/String;)Ljava/lang/Class;", 0, "checkName"))),
    ),
    GuardedPackage("com.fasterxml.jackson.databind.introspect", guarded("AnnotatedConstructor", "AnnotatedMethod", "AnnotatedField")),
    GuardedPackage("com.fasterxml.jackson.databind.ser", guarded("BeanPropertyWriter")),
    GuardedPackage("com.fasterxml.jackson.databind.deser", guarded("BuilderBasedDeserializer")),
    GuardedPackage(
        "com.fasterxml.jackson.databind.deser.impl",
        guarded("BeanAsArrayBuilderDeserializer", "FieldProperty", "InnerClassProperty", "MethodProperty", "SetterlessProperty"),
    ),
    GuardedPackage(
        "com.fasterxml.jackson.databind.deser.std",
        guarded(
            "DateDeserializers\$CalendarDeserializer", "FromStringDeserializer\$Std",
            "StdKeyDeserializer\$StringCtorKeyDeserializer", "StdKeyDeserializer\$StringFactoryKeyDeserializer",
        ),
    ),
    GuardedPackage("com.fasterxml.jackson.databind.util", guarded("ClassUtil")),
    GuardedPackage(
        "com.fasterxml.jackson.module.kotlin",
        guarded(
            "MethodValueCreator\$Companion", "ValueClassBoxConverter", "ValueClassSerializer\$StaticJsonValue", "ValueClassStaticJsonKeySerializer",
            "ValueClassUnboxKeySerializer", "ValueClassUnboxSerializer", "WrapsNullableValueClassBoxDeserializer",
        ),
    ),
)

/** Kotlin's reflection, which Jackson's Kotlin module calls constructors and properties with. */
private val KOTLIN_REFLECTION = listOf(
    GuardedPackage("kotlin.reflect.jvm.internal", guarded("KClassImpl\$Data", "ReflectKPropertyKt")),
    GuardedPackage(
        "kotlin.reflect.jvm.internal.calls",
        guarded(
            "CallerImpl\$AccessorForHiddenBoundConstructor", "CallerImpl\$AccessorForHiddenConstructor", "CallerImpl\$BoundConstructor",
            "CallerImpl\$Constructor", "CallerImpl\$FieldGetter", "CallerImpl\$FieldGetter\$BoundInstance", "CallerImpl\$FieldSetter",
            "CallerImpl\$FieldSetter\$BoundInstance", "CallerImpl\$FieldSetter\$BoundJvmStaticInObject", "CallerImpl\$Method", "InternalUnderlyingValOfInlineClass", "ValueClassAwareCaller",
        ),
    ),
)

/** Gson. Objects without a constructor of their own come out of `UnsafeAllocator`, all others are built and filled here. */
private val GSON = listOf(
    GuardedPackage(
        "com.google.gson.internal",
        guarded("ConstructorConstructor\$9") + listOf("UnsafeAllocator\$1", "UnsafeAllocator\$2", "UnsafeAllocator\$3").map {
            GuardedClass(it, EntryGuard("newInstance(Ljava/lang/Class;)Ljava/lang/Object;", 0, "check"), isGuardedByCall = false)
        },
    ),
    GuardedPackage(
        "com.google.gson.internal.bind",
        guarded("ReflectiveTypeAdapterFactory\$2", "ReflectiveTypeAdapterFactory\$RecordAdapter", "TypeAdapters\$23"),
    ),
)

/**
 * Every connection of OkHttp is opened here: that of a client made by hand, by a subclass or by another
 * library, with whatever resolver or proxy choice, and those of web sockets and redirects.
 */
private val CONNECTIONS = GuardedPackage(
    "okhttp3.internal.connection",
    listOf(GuardedClass("ConnectPlan", EntryGuard("connectSocket()V", THIS, "checkConnection"), isGuardedByCall = false)),
)

/**
 * Single helpers of other libraries that call, read, open or look up what they are given. Several are
 * private: a plugin's reflection reaches these too.
 */
private val HELPERS = listOf(
    GuardedPackage("org.json", listOf(GuardedClass("JSONObject", ownCalls = "isRecordType"))),
    GuardedPackage("okhttp3.internal", guarded("_UtilJvmKt")),
    GuardedPackage("kotlin.io", guarded("TextStreamsKt")),
    GuardedPackage("io.ktor.http.content", guarded("URIFileContent")),
    GuardedPackage("io.ktor.util.network", guarded("NetworkAddressJvmKt")),
    GuardedPackage("androidx.lifecycle.viewmodel.internal", guarded("JvmViewModelProviders")),
    GuardedPackage("androidx.compose.ui.text.platform", guarded("ReflectionUtil")),
    GuardedPackage("androidx.compose.runtime.reflect", guarded("ComposableMethod")),
    GuardedPackage(
        "androidx.compose.ui.platform",
        listOf(GuardedClass("DesktopUriHandler", EntryGuard("openUri(Ljava/lang/String;)V", 0, "checkOpened"), isGuardedByCall = false)),
    ),
    GuardedPackage("androidx.lifecycle", guarded("ClassesInfoCache\$MethodReference", "Lifecycling")),
    GuardedPackage("com.lagradost.cloudstream3.utils", guarded("JsUnpacker\$Companion")),
    GuardedPackage("kotlinx.coroutines.internal", listOf(GuardedClass("ExceptionsConstructorKt", rule = "OfCopies"))),
    GuardedPackage("kotlinx.serialization.internal", guarded("PlatformKt")),
    GuardedPackage("okhttp3.internal.platform", guarded("Jdk8WithJettyBootPlatform")),
)

/**
 * Every library class that calls members by reflection for whoever asks. `GuardedLibrariesTest` looks
 * through the class path of the sidecar and fails when one is neither here nor reviewed there.
 */
internal val GUARDED_PACKAGES: List<GuardedPackage> = listOf(SCRIPTS) + SCRIPT_COMPILER + JACKSON + KOTLIN_REFLECTION + GSON + HELPERS + CONNECTIONS
