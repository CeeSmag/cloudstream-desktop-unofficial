package com.lagradost.runtime.library

/**
 * A guard at the start of a method: `LibraryCallGuard.[guard]` gets the argument numbered [argument].
 * [method] is its name and descriptor.
 */
internal class EntryGuard(val method: String, val argument: Int, val guard: String)

/**
 * A library class that gets guards: at the start of methods ([entries]), and before each reflective
 * call in it unless [isGuardedByCall] is `false`.
 */
internal class GuardedClass(val name: String, vararg val entries: EntryGuard, val isGuardedByCall: Boolean = true)

internal class GuardedPackage(val name: String, val classes: List<GuardedClass>)

private fun guarded(vararg names: String) = names.map { GuardedClass(it) }

/**
 * Rhino, the script engine. Scripts see Java objects through `JavaMembers`, and everything they call
 * goes through `MemberBox`; both ask the common rule, so a script may use what the plugin handed it
 * (its own objects, texts, lists, maps) but not what the plugin itself could not.
 */
private val SCRIPTS = GuardedPackage(
    "org.mozilla.javascript",
    guarded(
        "MemberBox", "ScriptableObject", "FunctionObject", "Delegator", "FieldAndMethods", "NativeJavaObject",
        "Kit", "Context", "JavaToJSONConverters",
    ) + listOf(
        GuardedClass("JavaMembers", EntryGuard("<init>(Lorg/mozilla/javascript/Scriptable;Ljava/lang/Class;Z)V", 1, "checkMembers")),
        // Makes its adapter by reflection too; what matters is what the adapter is built on.
        GuardedClass(
            "JavaAdapter",
            EntryGuard(ADAPTER, 1, "checkMembers"),
            EntryGuard(ADAPTER, 2, "checkParents"),
            isGuardedByCall = false,
        ),
    ),
)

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
        listOf(GuardedClass("TypeFactory", EntryGuard("findClass(Ljava/lang/String;)Ljava/lang/Class;", 0, "checkName"), isGuardedByCall = false)),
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
            "CallerImpl\$Constructor", "CallerImpl\$FieldGetter", "CallerImpl\$FieldSetter", "CallerImpl\$FieldSetter\$BoundInstance",
            "CallerImpl\$FieldSetter\$BoundJvmStaticInObject", "CallerImpl\$Method", "InternalUnderlyingValOfInlineClass", "ValueClassAwareCaller",
        ),
    ),
)

/**
 * Every library class that calls members by reflection for whoever asks. `GuardedLibrariesTest` looks
 * through the class path of the sidecar and fails when one is neither here nor reviewed there.
 */
internal val GUARDED_PACKAGES: List<GuardedPackage> = listOf(SCRIPTS) + JACKSON + KOTLIN_REFLECTION
