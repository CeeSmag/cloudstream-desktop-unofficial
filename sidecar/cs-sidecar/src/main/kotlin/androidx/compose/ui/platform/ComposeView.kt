package androidx.compose.ui.platform

import android.content.Context
import android.util.AttributeSet
import android.view.View
import android.view.ViewGroup
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/**
 * Desktop bridge for Android's `ViewCompositionStrategy` used by Compose-based CloudStream plugins
 * inside `DialogFragment.onCreateView`.
 */
interface ViewCompositionStrategy {
    object DisposeOnViewTreeLifecycleDestroyed : ViewCompositionStrategy
    object DisposeOnDetachedFromWindow : ViewCompositionStrategy
    object DisposeOnDetachedFromWindowOrReleasedFromPool : ViewCompositionStrategy
}

/** Android's view with Compose content in it. The settings host composes the content at the view's place. */
abstract class AbstractComposeView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0,
) : ViewGroup(context, attrs, defStyleAttr) {
    /** Measures the composed content for two measure specs; set by the host while it lays the window out. */
    internal var measurer: ((Int, Int) -> Long)? = null

    /** Whether the content decides the size, so that the view has to be asked again when it changes. */
    internal var sizedByContent = false
        private set

    @Composable
    abstract fun Content()

    /** Whether there is anything to compose yet. */
    internal open val hasContent: Boolean get() = true

    fun setViewCompositionStrategy(strategy: ViewCompositionStrategy) = Unit

    fun createComposition() = Unit

    open fun disposeComposition() = Unit

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val exact = MeasureSpec.getMode(widthMeasureSpec) == MeasureSpec.EXACTLY &&
            MeasureSpec.getMode(heightMeasureSpec) == MeasureSpec.EXACTLY
        sizedByContent = !exact
        val measure = measurer
        if (exact || measure == null) {
            setMeasuredDimension(resolveSize(0, widthMeasureSpec), resolveSize(0, heightMeasureSpec))
            return
        }
        val size = measure(widthMeasureSpec, heightMeasureSpec)
        setMeasuredDimension(
            resolveSize((size shr 32).toInt(), widthMeasureSpec),
            resolveSize(size.toInt(), heightMeasureSpec),
        )
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) = Unit
}

/** Desktop bridge for Android's `androidx.compose.ui.platform.ComposeView`. */
open class ComposeView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0,
) : AbstractComposeView(context, attrs, defStyleAttr) {
    private var composed: (@Composable () -> Unit)? by mutableStateOf(null)

    override val hasContent: Boolean get() = composed != null

    @Composable
    override fun Content() {
        composed?.invoke()
    }

    fun setContent(content: @Composable () -> Unit) {
        composed = content
        requestLayout()
    }

    override fun disposeComposition() {
        composed = null
        requestLayout()
    }
}
