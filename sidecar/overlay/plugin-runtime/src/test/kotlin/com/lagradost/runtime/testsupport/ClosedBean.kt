package com.lagradost.runtime.testsupport

/** A class of the program itself: no plugin may name it, make one or look into one. */
open class ClosedBean() {
    @JvmField
    var field: String? = "made up"
    private val hidden = "made up"
    var name: String? = null

    constructor(name: String) : this() {
        this.name = name
    }

    fun shout(): String = "$name!"
}

@JvmField
val sharedText: String = "made up"
