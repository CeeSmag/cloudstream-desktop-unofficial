package sidecar

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.DesktopContextProvider
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.unit.Density
import com.lagradost.runtime.loader.ApiResolver
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNotNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

/**
 * Verifies that Compose Multiplatform Desktop + the Android-Compose binary-compatibility bridges
 * resolve with exact Android JVM descriptors and render offscreen via [ImageComposeScene].
 */
class ComposeBridgeLinkageTest {

    @Test
    fun androidComposeBridgeSignaturesMatchExactly() {
        val loader = this::class.java.classLoader
        val required = listOf(
            Triple(
                "androidx/compose/ui/platform/ComposeView",
                "<init>",
                "(Landroid/content/Context;Landroid/util/AttributeSet;IILkotlin/jvm/internal/DefaultConstructorMarker;)V",
            ),
            Triple(
                "androidx/compose/ui/platform/ComposeView",
                "setContent",
                "(Lkotlin/jvm/functions/Function2;)V",
            ),
            Triple(
                "androidx/compose/ui/platform/ComposeView",
                "setViewCompositionStrategy",
                "(Landroidx/compose/ui/platform/ViewCompositionStrategy;)V",
            ),
            Triple(
                "androidx/compose/ui/platform/AndroidCompositionLocals_androidKt",
                "getLocalContext",
                "()Landroidx/compose/runtime/ProvidableCompositionLocal;",
            ),
            Triple(
                "androidx/compose/material3/AndroidAlertDialog_androidKt",
                "AlertDialog-Oix01E0",
                "(Lkotlin/jvm/functions/Function0;Lkotlin/jvm/functions/Function2;Landroidx/compose/ui/Modifier;Lkotlin/jvm/functions/Function2;Lkotlin/jvm/functions/Function2;Lkotlin/jvm/functions/Function2;Lkotlin/jvm/functions/Function2;Landroidx/compose/ui/graphics/Shape;JJJJFLandroidx/compose/ui/window/DialogProperties;Landroidx/compose/runtime/Composer;III)V",
            ),
            Triple(
                "androidx/compose/ui/viewinterop/AndroidView_androidKt",
                "AndroidView",
                "(Lkotlin/jvm/functions/Function1;Landroidx/compose/ui/Modifier;Lkotlin/jvm/functions/Function1;Landroidx/compose/runtime/Composer;II)V",
            ),
        )

        for ((owner, name, desc) in required) {
            val clazz = ApiResolver.classOrNull(loader, owner)
            assertNotNull(clazz, "Missing bridged class $owner")
            assertTrue(
                ApiResolver.resolvesExactly(clazz!!, name, desc, isMethod = true),
                "Exact JVM signature mismatch for $owner.$name$desc",
            )
            if (name != "<init>") {
                assertFalse(
                    ApiResolver.isNeutralisedCall(loader, owner, name, desc),
                    "PluginBytecodeTransformer must NOT neutralize $owner.$name$desc",
                )
            }
        }
    }

    @Test
    fun composeViewCapturesContentAndStrategy() {
        val view = ComposeView(DesktopContextProvider.context)
        view.setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnViewTreeLifecycleDestroyed)
        assertEquals(ViewCompositionStrategy.DisposeOnViewTreeLifecycleDestroyed, view.strategy)
        view.setContent { Text("hello") }
        assertNotNull(view.content)
        view.disposeComposition()
        assertEquals(null, view.content)
    }

    @Test
    fun imageComposeSceneRendersNonBlankPixelsOffscreen() {
        val scene = ImageComposeScene(
            width = 120,
            height = 80,
            density = Density(1f),
            content = {
                Box(modifier = Modifier.fillMaxSize().background(Color(0xFF3366FF))) {
                    Text("Settings", color = Color.White)
                }
            },
        )
        try {
            val image = scene.render(0L)
            assertEquals(120, image.width)
            assertEquals(80, image.height)
            val bytes = image.encodeToData()?.bytes
            assertNotNull(bytes)
            assertTrue(bytes!!.size > 100, "Expected non-trivial rendered PNG image")
        } finally {
            scene.close()
        }
    }

    @Test
    fun clipboardAndExternalUrlHooksWorkWithoutOsAccess() {
        val ctx = DesktopContextProvider.context
        val manager = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        manager.clearPrimaryClip()
        assertFalse(manager.hasPrimaryClip())
        ClipboardManager.setHostInjectedText("sample-token")
        assertTrue(manager.hasPrimaryClip())
        assertEquals("sample-token", manager.primaryClip.getItemAt(0).coerceToText(ctx).toString())
        manager.setPrimaryClip(ClipData.newPlainText("copied", "abc"))
        assertEquals("abc", manager.primaryClip.getItemAt(0).text.toString())
        manager.clearPrimaryClip()

        var captured: String? = null
        Context.externalUrlHandler = java.util.function.Consumer { captured = it }
        try {
            ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://example.test/login")))
            assertEquals("https://example.test/login", captured)
        } finally {
            Context.externalUrlHandler = null
        }
    }

    @Test
    fun stateListDrawableExtendsDrawable() {
        val drawable = android.graphics.drawable.StateListDrawable()
        val child = android.graphics.drawable.ColorDrawable(0xFF112233.toInt())
        drawable.addState(intArrayOf(), child)
        assertTrue(drawable is android.graphics.drawable.Drawable)
        assertEquals(1, drawable.stateCount)
        assertEquals(child, drawable.getStateDrawable(0))
    }
}
