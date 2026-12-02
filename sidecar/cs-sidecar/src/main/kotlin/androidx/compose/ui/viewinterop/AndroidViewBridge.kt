@file:JvmName("AndroidView_androidKt")

package androidx.compose.ui.viewinterop

import android.content.Context
import android.view.View
import android.webkit.WebView
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Desktop bridge for Android's `AndroidView` composable.
 * Runs the plugin's `factory` and `update` callbacks against [LocalContext]. When the plugin builds
 * an embedded `WebView` (for example, an OAuth/account login screen), the URL is already reported to
 * the trusted host via `WebView.loadUrlHandler` and a clean desktop notice is shown instead of a
 * blank surface.
 */
@Composable
fun <T : View> AndroidView(
    factory: (Context) -> T,
    modifier: Modifier = Modifier,
    update: (T) -> Unit = {},
) {
    val context = LocalContext.current
    val view = remember(context) { runCatching { factory(context) }.getOrNull() }
    if (view != null) {
        DisposableEffect(view) {
            runCatching { update(view) }
            onDispose {}
        }
        if (view is WebView) {
            WebViewDesktopNotice(url = view.url, modifier = modifier)
        }
    }
}

@Composable
private fun WebViewDesktopNotice(url: String?, modifier: Modifier) {
    val host = remember(url) { extractHost(url) }
    Column(
        verticalArrangement = Arrangement.spacedBy(8.dp),
        modifier = modifier
            .fillMaxWidth()
            .background(Color(0xFF161926), RoundedCornerShape(12.dp))
            .border(1.dp, Color(0xFF2B324A), RoundedCornerShape(12.dp))
            .padding(16.dp),
    ) {
        Text(
            text = "Web sign-in runs in your browser on desktop",
            color = Color(0xFFE8ECF8),
            fontSize = 14.sp,
            fontWeight = FontWeight.SemiBold,
        )
        Text(
            text = if (host != null) {
                "Use the bar below to open $host in your browser, then copy your token and click Paste."
            } else {
                "Sign in using your browser, then copy your token and click Paste in the bar below."
            },
            color = Color(0xFFA0A8C0),
            fontSize = 12.sp,
        )
    }
}

private fun extractHost(url: String?): String? =
    url?.let { runCatching { java.net.URI(it).host }.getOrNull() }?.takeIf { it.isNotBlank() }
