package com.lagradost.runtime.loader.stubs

import com.lagradost.runtime.library.LibraryCallGuard
import kotlin.jvm.internal.Intrinsics

/**
 * Stands in for Kotlin's check that a class is there, which finds any class of the program and starts it.
 * For one closed to plugins the answer is that there is none. Stateless.
 */
object ClassSearchStub {

    /** @throws ClassNotFoundException as the original does */
    @JvmStatic
    fun checkHasClass(internalName: String) {
        LibraryCallGuard.checkName(internalName.replace('/', '.'))
        Intrinsics.checkHasClass(internalName)
    }

    @JvmStatic
    fun checkHasClass(internalName: String, version: String?) {
        LibraryCallGuard.checkName(internalName.replace('/', '.'))
        Intrinsics.checkHasClass(internalName, version)
    }
}
