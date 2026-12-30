package com.lagradost.runtime.security

import com.lagradost.runtime.loader.RawSocketRemapper
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRef
import com.lagradost.runtime.security.GuardedMemberPolicy.MemberRule

/**
 * The stand-ins' own package. Plugin code has to be able to name it, because the rewrites put it there,
 * but only the members they put there are open: the rest keeps the guards' own settings (the folders of
 * plugins, the way to the app). Trusted plugins are not asked.
 */
internal object StandIns {

    private const val PACKAGE = "com/lagradost/runtime/loader/stubs/"
    private const val SUPER_CALLS = PACKAGE + "SuperCallStub"
    private const val REQUESTS = PACKAGE + "RequestsStub"

    /** Types that take the place of whole types, with all their members. */
    private val WHOLE_TYPES: Set<String> = RawSocketRemapper.STAND_INS + KotlinReflectionPolicy.CHECKED_REFERENCES.values

    private val MEMBERS: Set<MemberRef> by lazy {
        val replacements = (CallRewrites.all().values + GuardedMemberPolicy.allRedirects().values).map { MemberRef(it.owner, it.name, it.descriptor) }
        val checks = FileRules.Check.entries.map { MemberRef(FileRules.STUB, it.function, it.descriptor) } + FileRules.CHILD_CHECKS
        val others = listOf(
            MemberRef(SUPER_CALLS, "check", "(Ljava/lang/String;)V"),
            MemberRef(REQUESTS, "attachGlobalBaseClient", "(Lcom/lagradost/nicehttp/Requests;)V"),
        )
        (replacements + checks + others).toSet()
    }

    fun isGuardedOwner(internalName: String): Boolean =
        internalName.startsWith(PACKAGE) && internalName !in WHOLE_TYPES && internalName.substringBefore('$') !in WHOLE_TYPES

    fun ruleFor(ref: MemberRef): MemberRule? = if (ref in MEMBERS) MemberRule.Allow else null
}
