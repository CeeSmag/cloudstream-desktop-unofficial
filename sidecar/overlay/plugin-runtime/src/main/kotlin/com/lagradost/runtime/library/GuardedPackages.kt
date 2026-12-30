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
 * Every library class that calls members by reflection for whoever asks. `LibraryGuardsTest` looks
 * through the class path and fails when one is neither here nor among those reviewed there.
 */
internal val GUARDED_PACKAGES: List<GuardedPackage> = listOf(SCRIPTS)
