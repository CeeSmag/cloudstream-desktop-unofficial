@file:JvmName("RefusedOpener")

package com.example.helpers.opener

import androidx.compose.ui.platform.UriHandler

/** A made-up plugin that has Compose open an address with whatever program of the PC belongs to it. */
fun programOfAddress(): Any? {
    val maker = Class.forName("androidx.compose.ui.platform.PlatformUriHandler_desktopKt").getMethod("createPlatformUriHandler")
    return (maker.invoke(null) as UriHandler).openUri("made-up-by-a-test:nothing")
}
