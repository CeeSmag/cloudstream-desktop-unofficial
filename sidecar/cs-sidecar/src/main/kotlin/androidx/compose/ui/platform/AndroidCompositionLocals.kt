@file:JvmName("AndroidCompositionLocals_androidKt")

package androidx.compose.ui.platform

import android.content.Context
import android.content.DesktopContextProvider
import androidx.compose.runtime.ProvidableCompositionLocal
import androidx.compose.runtime.staticCompositionLocalOf

/**
 * Desktop bridge for Android's `LocalContext` composition local.
 * Defaults to [DesktopContextProvider.context] and is overridden per settings session with the
 * plugin's own `AppCompatActivity`-backed `Context`.
 */
val LocalContext: ProvidableCompositionLocal<Context> = staticCompositionLocalOf {
    DesktopContextProvider.context
}
