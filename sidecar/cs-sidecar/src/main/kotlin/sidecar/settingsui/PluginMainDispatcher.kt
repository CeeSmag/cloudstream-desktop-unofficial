package sidecar.settingsui

import android.os.DesktopMainThread
import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.Delay
import kotlinx.coroutines.InternalCoroutinesApi
import kotlinx.coroutines.MainCoroutineDispatcher
import kotlinx.coroutines.Runnable
import kotlinx.coroutines.internal.MainDispatcherFactory
import java.util.concurrent.TimeUnit
import kotlin.coroutines.CoroutineContext

/**
 * `Dispatchers.Main` for plugins: the one thread their views live on, as on Android. Found through
 * `META-INF/services`, before the one for Swing, whose thread is another one.
 */
@OptIn(InternalCoroutinesApi::class)
class PluginMainDispatcherFactory : MainDispatcherFactory {
    override val loadPriority: Int get() = Int.MAX_VALUE / 2
    override fun createDispatcher(allFactories: List<MainDispatcherFactory>): MainCoroutineDispatcher = PluginMainDispatcher
}

@OptIn(InternalCoroutinesApi::class)
internal object PluginMainDispatcher : MainCoroutineDispatcher(), Delay {
    override val immediate: MainCoroutineDispatcher = Immediate

    override fun dispatch(context: CoroutineContext, block: Runnable) {
        DesktopMainThread.post(block)
    }

    override fun scheduleResumeAfterDelay(timeMillis: Long, continuation: CancellableContinuation<Unit>) {
        val pending = DesktopMainThread.executor().schedule(
            { with(continuation) { resumeUndispatched(Unit) } }, timeMillis, TimeUnit.MILLISECONDS,
        )
        continuation.invokeOnCancellation { pending.cancel(false) }
    }

    override fun toString(): String = "Dispatchers.Main"

    /** Runs at once when already on the main thread. */
    private object Immediate : MainCoroutineDispatcher() {
        override val immediate: MainCoroutineDispatcher get() = this
        override fun isDispatchNeeded(context: CoroutineContext): Boolean = !DesktopMainThread.isCurrent()
        override fun dispatch(context: CoroutineContext, block: Runnable) {
            DesktopMainThread.post(block)
        }

        override fun toString(): String = "Dispatchers.Main.immediate"
    }
}
