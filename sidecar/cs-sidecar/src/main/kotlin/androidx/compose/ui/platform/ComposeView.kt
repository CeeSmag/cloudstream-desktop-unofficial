package androidx.compose.ui.platform

import android.content.Context
import android.util.AttributeSet
import android.view.View
import androidx.compose.runtime.Composable
import com.lagradost.cloudstream3.desktop.shadowui.ShadowUi

/**
 * Desktop bridge for Android's `ViewCompositionStrategy` used by Compose-based CloudStream plugins
 * inside `DialogFragment.onCreateView`.
 */
interface ViewCompositionStrategy {
    object DisposeOnViewTreeLifecycleDestroyed : ViewCompositionStrategy
    object DisposeOnDetachedFromWindow : ViewCompositionStrategy
    object DisposeOnDetachedFromWindowOrReleasedFromPool : ViewCompositionStrategy
}

/**
 * Desktop bridge for Android's `androidx.compose.ui.platform.ComposeView`.
 * Captures the plugin's `@Composable` lambda so the offscreen `ImageComposeScene` host renders
 * it directly edge-to-edge when pushed onto `ShadowUi`.
 */
open class ComposeView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0,
) : View(context, attrs, defStyleAttr) {

    @Volatile
    var content: (@Composable () -> Unit)? = null
        private set

    @Volatile
    var strategy: ViewCompositionStrategy = ViewCompositionStrategy.DisposeOnViewTreeLifecycleDestroyed
        private set

    fun setViewCompositionStrategy(strategy: ViewCompositionStrategy) {
        this.strategy = strategy
    }

    fun setContent(content: @Composable () -> Unit) {
        this.content = content
        ShadowUi.bump()
    }

    fun disposeComposition() {
        this.content = null
        ShadowUi.bump()
    }
}
