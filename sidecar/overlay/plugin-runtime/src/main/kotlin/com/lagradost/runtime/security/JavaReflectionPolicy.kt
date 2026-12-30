package com.lagradost.runtime.security

import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRule

/**
 * The members of `java.lang.reflect` (and `Class.newInstance`) that call, read, write or open
 * something. They go to `ReflectionStub`, which judges the member they are used on.
 *
 * Unlike the other tables this one names what is guarded and leaves the rest open: the types only
 * describe apart from these. `GuardedMemberPolicyTest` fails when a newer JDK adds a member here.
 */
object JavaReflectionPolicy {

    const val STUB = "com/lagradost/runtime/loader/stubs/ReflectionStub"

    private const val METHOD = "java/lang/reflect/Method"
    private const val FIELD = "java/lang/reflect/Field"
    private const val CONSTRUCTOR = "java/lang/reflect/Constructor"
    private const val ACCESSIBLE = "java/lang/reflect/AccessibleObject"
    private const val CLASS = "java/lang/Class"

    private val OWNERS = setOf(METHOD, FIELD, CONSTRUCTOR, ACCESSIBLE, CLASS)

    private val PRIMITIVES = mapOf(
        "Boolean" to "Z", "Byte" to "B", "Char" to "C", "Short" to "S",
        "Int" to "I", "Long" to "J", "Float" to "F", "Double" to "D",
    )

    private val REDIRECTS: Map<MemberRef, MemberRule.Redirect> = LinkedHashMap<MemberRef, MemberRule.Redirect>().apply {
        guard(METHOD, "invoke", "(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;")
        guard(CONSTRUCTOR, "newInstance", "([Ljava/lang/Object;)Ljava/lang/Object;")
        guard(CLASS, "newInstance", "()Ljava/lang/Object;")
        guard(FIELD, "get", "(Ljava/lang/Object;)Ljava/lang/Object;")
        guard(FIELD, "set", "(Ljava/lang/Object;Ljava/lang/Object;)V")
        for ((type, descriptor) in PRIMITIVES) {
            guard(FIELD, "get$type", "(Ljava/lang/Object;)$descriptor")
            guard(FIELD, "set$type", "(Ljava/lang/Object;$descriptor)V")
        }
        for (owner in listOf(METHOD, FIELD, CONSTRUCTOR, ACCESSIBLE)) {
            guard(owner, "setAccessible", "(Z)V", receiver = ACCESSIBLE)
            guard(owner, "trySetAccessible", "()Z", receiver = ACCESSIBLE)
            val several = "([L$ACCESSIBLE;Z)V"
            put(MemberRef(owner, "setAccessible", several), MemberRule.Redirect(STUB, "setAccessible", several, instance = false))
        }
    }

    private val GUARDED_NAMES: Map<String, Set<String>> =
        REDIRECTS.keys.groupBy({ it.owner }, { it.name }).mapValues { it.value.toSet() }

    fun isGuardedOwner(internalName: String): Boolean = internalName in OWNERS

    /** The rule for one member; a guarded name with an unknown signature is denied (`null`). */
    fun ruleFor(ref: MemberRef): MemberRule? =
        REDIRECTS[ref] ?: if (ref.name in GUARDED_NAMES.getValue(ref.owner)) null else MemberRule.Allow

    /** Every redirected member, for drift tests and diagnostics. */
    fun allRedirects(): Map<MemberRef, MemberRule.Redirect> = REDIRECTS

    private fun MutableMap<MemberRef, MemberRule.Redirect>.guard(
        owner: String,
        name: String,
        descriptor: String,
        receiver: String = owner,
    ) {
        put(MemberRef(owner, name, descriptor), MemberRule.Redirect(STUB, name, descriptor.replaceFirst("(", "(L$receiver;"), instance = true))
    }
}
