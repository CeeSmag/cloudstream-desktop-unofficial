package com.lagradost.runtime.security

import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRule

/**
 * Member-level policy for Kotlin's own reflection, the counterpart of the `java.lang.reflect` rewrites.
 *
 * Plugins touch these types all the time without reflecting on anything: `Foo::class`, `typeOf`,
 * `by` delegates, `::foo`. What needs a guard is only where a **callable** of a class is handed out
 * or used, because kotlin-reflect's callables can be called without naming `call` (they are
 * `Function0..22` as well). Each member is therefore one of:
 *
 * - `Allow`: it describes something (names, flags, types) or gives a class object, as `java.lang.Class` does.
 * - `Redirect`: it hands out, opens or runs members. The call goes to [STUB], which asks
 *   `ReflectionStub.isReflectionAllowed` about the Java members behind them.
 * - not listed: denied. A type or member a newer Kotlin adds stays denied until it is reviewed;
 *   `KotlinReflectionPolicyTest` names it.
 *
 * References (`Foo::bar` and what `by` compiles to) are objects the plugin makes itself. Their base
 * classes are replaced by checked ones ([CHECKED_REFERENCES]), so their constructors are denied here.
 *
 * Stateless and immutable: safe to use from any thread.
 */
object KotlinReflectionPolicy {

    const val STUB = "com/lagradost/runtime/loader/stubs/KotlinReflectionStub"

    private const val REFLECT = "kotlin/reflect/"
    private const val INTERNAL = "kotlin/jvm/internal/"
    private const val CHECKED_PREFIX = "com/lagradost/runtime/loader/stubs/CheckedReferences$"

    /** Library class of a reference -> the checked class that takes its place in plugin code. */
    val CHECKED_REFERENCES: Map<String, String> = (
        listOf(
            "FunctionReference", "FunctionReferenceImpl", "FunInterfaceConstructorReference",
            "LocalVariableReference", "MutableLocalVariableReference",
        ) +
            listOf("PropertyReference", "MutablePropertyReference").flatMap { kind ->
                (0..2).flatMap { listOf("$kind$it", "$kind${it}Impl") }
            }
        ).associate { INTERNAL + it to CHECKED_PREFIX + it }

    /** The other types in [INTERNAL] that a reflection guard has to know. */
    private val OTHER_REFERENCES = setOf(
        "CallableReference", "PropertyReference", "MutablePropertyReference",
        "AdaptedFunctionReference",
    ).map { INTERNAL + it }.toSet()

    private val REFLECTION = INTERNAL + "Reflection"
    private val FACTORY = INTERNAL + "ReflectionFactory"

    private val CONTAINERS = setOf(
        REFLECT + "KClass", REFLECT + "KDeclarationContainer",
        INTERNAL + "ClassBasedDeclarationContainer", INTERNAL + "ClassReference", INTERNAL + "PackageReference",
    )

    private val PROPERTIES = (0..2).map { "KProperty$it" } + (0..2).map { "KMutableProperty$it" }

    /** `getter` and `setter` of a property, which are functions. */
    private val ACCESSORS = (0..2).flatMap { listOf("KProperty$it\$Getter", "KMutableProperty$it\$Setter") }.map { REFLECT + it }.toSet()

    /** Every interface a callable can be used through. */
    private val CALLABLES = ACCESSORS + (
        listOf("KCallable", "KFunction", "KProperty", "KMutableProperty", "KProperty\$Accessor", "KProperty\$Getter", "KMutableProperty\$Setter") +
            PROPERTIES
        ).map { REFLECT + it }

    /** Types that only describe: every member is fine. */
    private val DESCRIBING = setOf(
        "KAnnotatedElement", "KClassifier", "KParameter", "KParameter\$Kind", "KType", "KTypeParameter",
        "KTypeProjection", "KTypeProjection\$Companion", "KVariance", "KVisibility",
        "KClasses", "KClassesImplKt", "TypeOfKt", "TypesJVMKt",
        "full/KAnnotatedElements", "full/KTypes", "full/NoSuchPropertyException",
        "full/IllegalCallableAccessException", "full/IllegalPropertyDelegateAccessException",
        "jvm/KClassesJvm", "jvm/KTypesJvm", "jvm/ExperimentalReflectionOnLambdas",
        "jvm/internal/KotlinReflectionInternalError",
    ).map { REFLECT + it }.toSet()

    private val OF_ANY_OBJECT = setOf("equals", "hashCode", "toString", "getClass")

    private val ON_CALLABLES = OF_ANY_OBJECT + setOf(
        "getName", "getParameters", "getReturnType", "getTypeParameters", "getVisibility", "getAnnotations",
        "isFinal", "isOpen", "isAbstract", "isSuspend", "isInline", "isExternal", "isOperator", "isInfix",
        "isLateinit", "isConst", "getProperty",
    )

    private val ON_REFERENCES = ON_CALLABLES +
        setOf("getOwner", "getSignature", "getBoundReceiver", "getArity", "receiver", "NO_RECEIVER")

    private val ON_CONTAINERS = OF_ANY_OBJECT + setOf(
        "getSimpleName", "getQualifiedName", "getNestedClasses", "getSealedSubclasses", "getTypeParameters",
        "getSupertypes", "getVisibility", "getAnnotations", "getJClass", "isInstance", "isFinal", "isOpen",
        "isAbstract", "isSealed", "isData", "isInner", "isCompanion", "isFun", "isValue",
    )

    /** Members of the remaining types that may be called directly. */
    private val OPEN_MEMBERS: Map<String, Set<String>> = mapOf(
        REFLECT + "full/KClasses" to setOf(
            "getCompanionObject", "getDefaultType", "createDefaultType", "getSuperclasses", "getAllSupertypes",
            "getAllSuperclasses", "isSubclassOf", "isSuperclassOf", "cast", "safeCast",
        ),
        REFLECT + "full/KCallables" to setOf(
            "getInstanceParameter", "getContextParameters", "getExtensionReceiverParameter", "getValueParameters",
            "findParameterByName",
        ),
        REFLECT + "full/KClassifiers" to setOf("createType", "createType\$default", "getStarProjectedType"),
        REFLECT + "jvm/KCallablesJvm" to setOf("isAccessible"),
        // These give `java.lang.reflect` objects, which `ReflectionStub` guards.
        REFLECT + "jvm/ReflectJvmMapping" to setOf(
            "getJavaField", "getJavaGetter", "getJavaSetter", "getJavaMethod", "getJavaConstructor", "getJavaType",
        ),
        // A lambda's own description; Kotlin cannot call it.
        REFLECT + "jvm/ReflectLambdaKt" to setOf("reflect"),
        REFLECTION to setOf(
            "createKotlinClass", "getOrCreateKotlinClass", "getOrCreateKotlinClasses", "getOrCreateKotlinPackage",
            "renderLambdaToString", "typeOf", "nullableTypeOf", "typeParameter", "setUpperBounds", "platformType",
            "mutableCollectionType", "nothingType",
        ),
        INTERNAL + "AdaptedFunctionReference" to ON_REFERENCES + "<init>",
        FACTORY to emptySet(),
    )

    /**
     * Library classes that hold Kotlin callables of any class, or make them: kotlin-reflect's own
     * and the cache of Jackson's Kotlin module. Plugins have no use for them.
     */
    private val CALLABLE_SOURCES = listOf(
        "kotlin.reflect.jvm.internal.",
        "com.fasterxml.jackson.module.kotlin.ReflectionCache",
        "com.fasterxml.jackson.module.kotlin.ValueCreator",
        "com.fasterxml.jackson.module.kotlin.ConstructorValueCreator",
        "com.fasterxml.jackson.module.kotlin.MethodValueCreator",
    )

    private const val REFLECTION_ERROR = "kotlin.reflect.jvm.internal.KotlinReflectionInternalError"

    private val REDIRECTS: Map<MemberRef, MemberRule.Redirect> = redirects()

    /** Whether [className] (dotted) is closed to plugins altogether, by name and by reflection. */
    fun isClosedClass(className: String): Boolean =
        CALLABLE_SOURCES.any { className.startsWith(it) } && className != REFLECTION_ERROR

    /** Whether [internalName] is one of Kotlin's reflection types, known or not. */
    fun isGuardedOwner(internalName: String): Boolean =
        internalName.startsWith(REFLECT) || (internalName.startsWith(INTERNAL) && isGuardedInternal(internalName))

    private fun isGuardedInternal(name: String): Boolean =
        name in CHECKED_REFERENCES || name in OTHER_REFERENCES || name in CONTAINERS || name == REFLECTION || name == FACTORY

    /** The rule for one member, or `null` when it is denied. */
    fun ruleFor(ref: MemberRef): MemberRule? =
        REDIRECTS[ref] ?: if (isOpen(ref.owner, ref.name)) MemberRule.Allow else null

    /**
     * Whether a plugin may use [name] of [owner] directly, and therefore also through
     * `java.lang.reflect` (where a constructor is called `<init>`).
     */
    fun isOpen(owner: String, name: String): Boolean = when (owner) {
        in DESCRIBING -> true
        in CONTAINERS -> name in ON_CONTAINERS
        in ACCESSORS -> name in ON_CALLABLES || name == "invoke"
        in CALLABLES -> name in ON_CALLABLES
        in OPEN_MEMBERS -> name in OPEN_MEMBERS.getValue(owner)
        else -> (owner in CHECKED_REFERENCES || owner in OTHER_REFERENCES) && name in ON_REFERENCES
    }

    /** Every redirected member, for drift tests and diagnostics. */
    fun allRedirects(): Map<MemberRef, MemberRule.Redirect> = REDIRECTS

    private fun redirects(): Map<MemberRef, MemberRule.Redirect> {
        val table = LinkedHashMap<MemberRef, MemberRule.Redirect>()
        for (owner in listOf("KClass", "KDeclarationContainer").map { REFLECT + it } + (INTERNAL + "ClassBasedDeclarationContainer")) {
            table.onInterface(owner, "KDeclarationContainer", "getMembers", "()Ljava/util/Collection;")
        }
        table.onInterface(REFLECT + "KClass", "KClass", "getConstructors", "()Ljava/util/Collection;")
        table.onInterface(REFLECT + "KClass", "KClass", "getObjectInstance", "()Ljava/lang/Object;")
        for (owner in CALLABLES - (REFLECT + "KProperty\$Accessor")) {
            table.onInterface(owner, "KCallable", "call", "([Ljava/lang/Object;)Ljava/lang/Object;")
            table.onInterface(owner, "KCallable", "callBy", "(Ljava/util/Map;)Ljava/lang/Object;")
        }
        table.propertyAccess()
        table.staticHelpers()
        for (mutable in listOf("", "Mutable")) for (arity in 0..2) {
            val name = if (mutable.isEmpty()) "property$arity" else "mutableProperty$arity"
            table.asStatic(REFLECTION, name, "(L$INTERNAL${mutable}PropertyReference$arity;)L${REFLECT}K${mutable}Property$arity;")
        }
        table.asStatic(REFLECTION, "function", "(L${INTERNAL}FunctionReference;)L${REFLECT}KFunction;")
        return table
    }

    /** `get`, `set`, `getter`, `setter`, `getDelegate` and the property used as a function. */
    private fun MutableMap<MemberRef, MemberRule.Redirect>.propertyAccess() {
        accessor("KProperty", "getGetter", "KProperty\$Getter", also = "KMutableProperty")
        accessor("KMutableProperty", "getSetter", "KMutableProperty\$Setter")
        for (arity in 0..2) {
            accessor("KProperty$arity", "getGetter", "KProperty$arity\$Getter", also = "KMutableProperty$arity")
            accessor("KMutableProperty$arity", "getSetter", "KMutableProperty$arity\$Setter")
            val receivers = "Ljava/lang/Object;".repeat(arity)
            for (kind in listOf("KProperty$arity", "KMutableProperty$arity")) {
                for (name in listOf("get", "getDelegate", "invoke")) {
                    onInterface(REFLECT + kind, "KProperty$arity", name, "($receivers)Ljava/lang/Object;")
                }
            }
            onInterface(REFLECT + "KMutableProperty$arity", "KMutableProperty$arity", "set", "(${receivers}Ljava/lang/Object;)V")
        }
    }

    private fun MutableMap<MemberRef, MemberRule.Redirect>.accessor(property: String, name: String, result: String, also: String = property) {
        for (owner in setOf(property, also)) onInterface(REFLECT + owner, property, name, "()L$REFLECT$result;")
    }

    private fun MutableMap<MemberRef, MemberRule.Redirect>.staticHelpers() {
        val ofClass = "(L${REFLECT}KClass;)"
        val function = "L${REFLECT}KFunction;"
        val suspended = "Lkotlin/coroutines/Continuation;)Ljava/lang/Object;"
        val classes = REFLECT + "full/KClasses"
        for (name in LISTING_HELPERS) asStatic(classes, name, "${ofClass}Ljava/util/Collection;")
        asStatic(classes, "getPrimaryConstructor", ofClass + function)
        asStatic(classes, "getCompanionObjectInstance", "${ofClass}Ljava/lang/Object;")
        asStatic(classes, "createInstance", "${ofClass}Ljava/lang/Object;")
        asStatic(REFLECT + "full/KCallables", "callSuspend", "(L${REFLECT}KCallable;[Ljava/lang/Object;$suspended")
        asStatic(REFLECT + "full/KCallables", "callSuspendBy", "(L${REFLECT}KCallable;Ljava/util/Map;$suspended")
        asStatic(REFLECT + "full/KProperties", "getExtensionDelegate", "(L${REFLECT}KProperty1;)Ljava/lang/Object;")
        asStatic(REFLECT + "full/KProperties", "getExtensionDelegate", "(L${REFLECT}KProperty2;Ljava/lang/Object;)Ljava/lang/Object;")
        asStatic(REFLECT + "jvm/KCallablesJvm", "setAccessible", "(L${REFLECT}KCallable;Z)V")
        val mapping = REFLECT + "jvm/ReflectJvmMapping"
        asStatic(mapping, "getKotlinProperty", "(Ljava/lang/reflect/Field;)L${REFLECT}KProperty;")
        asStatic(mapping, "getKotlinFunction", "(Ljava/lang/reflect/Method;)$function")
        asStatic(mapping, "getKotlinFunction", "(Ljava/lang/reflect/Constructor;)$function")
    }

    private val LISTING_HELPERS: List<String>
        get() = listOf(
            "getDeclaredMembers", "getFunctions", "getStaticFunctions", "getMemberFunctions",
            "getMemberExtensionFunctions", "getDeclaredFunctions", "getDeclaredMemberFunctions",
            "getDeclaredMemberExtensionFunctions", "getStaticProperties", "getMemberProperties",
            "getMemberExtensionProperties", "getDeclaredMemberProperties", "getDeclaredMemberExtensionProperties",
        )

    /** [name] of the interface [owner]: the stub takes the receiver, typed as [receiver], first. */
    private fun MutableMap<MemberRef, MemberRule.Redirect>.onInterface(owner: String, receiver: String, name: String, descriptor: String) {
        val guarded = descriptor.replaceFirst("(", "(L$REFLECT$receiver;")
        put(MemberRef(owner, name, descriptor), MemberRule.Redirect(STUB, name, guarded, instance = true, onInterface = true))
    }

    private fun MutableMap<MemberRef, MemberRule.Redirect>.asStatic(owner: String, name: String, descriptor: String) {
        put(MemberRef(owner, name, descriptor), MemberRule.Redirect(STUB, name, descriptor, instance = false))
    }
}
