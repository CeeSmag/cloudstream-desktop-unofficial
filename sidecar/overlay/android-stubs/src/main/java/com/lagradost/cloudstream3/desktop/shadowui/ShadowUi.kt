package com.lagradost.cloudstream3.desktop.shadowui

import android.content.DialogInterface
import android.os.DesktopMainThread
import android.view.DesktopWindowOwner
import android.view.KeyEvent
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.getAndUpdate
import kotlinx.coroutines.flow.update
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong

/**
 * The windows a plugin's settings have open, lowest first, and what else the settings host must know:
 * whether something changed, a short message to show, a wish to start the app again.
 *
 * Overlay of the pinned file. Everything that touches a view runs on the one main thread
 * ([DesktopMainThread]); the flows may be read from any thread.
 */
object ShadowUi {
    val dialogs = MutableStateFlow<List<ShadowDialog>>(emptyList())

    /** Goes up with everything that may look different now. */
    val version = MutableStateFlow(0)
    val sessionPluginId = MutableStateFlow<String?>(null)
    val sessionProducedDialogs = MutableStateFlow(false)
    val sessionState = MutableStateFlow<SessionState>(SessionState.Idle)
    val toast = MutableStateFlow<ToastEvent?>(null)

    /** The plugin asked to start the app again ("Save and restart"). */
    val restartRequested = MutableStateFlow(false)

    val executor: ScheduledExecutorService get() = DesktopMainThread.executor()

    /** Whether the viewer last used the mouse and not the keyboard; without it, focus is shown. */
    @Volatile
    var touchMode: Boolean = true

    @Volatile
    var onSessionDismissed: ((pluginId: String) -> Unit)? = null

    private val dialogIds = AtomicLong(0)

    enum class SessionState { Idle, Running, Finished }
    data class ToastEvent(val text: String, val at: Long)

    fun beginSession(pluginId: String) {
        sessionPluginId.value = pluginId
        sessionProducedDialogs.value = false
        restartRequested.value = false
        toast.value = null
        sessionState.value = SessionState.Running
        dialogs.value = emptyList()
    }

    fun finishSessionDelayed(delayMillis: Long = 900) {
        val finish = Runnable { sessionState.compareAndSet(SessionState.Running, SessionState.Finished) }
        executor.schedule(finish, delayMillis, TimeUnit.MILLISECONDS)
    }

    fun endSession() {
        sessionState.value = SessionState.Idle
        sessionPluginId.value = null
        sessionProducedDialogs.value = false
        dialogs.value = emptyList()
        bump()
    }

    fun push(dialog: ShadowDialog) = add(dialog) { open -> open + dialog }

    /** For the activity's own window, which is below every dialog. */
    fun pushLowest(dialog: ShadowDialog) = add(dialog) { open -> listOf(dialog) + open }

    private fun add(dialog: ShadowDialog, place: (List<ShadowDialog>) -> List<ShadowDialog>) {
        dialogs.update { open -> if (open.any { it.sameAs(dialog) }) open else place(open) }
        dialog.window.decorView.setDesktopAttached(true)
        sessionProducedDialogs.value = true
        sessionState.compareAndSet(SessionState.Idle, SessionState.Finished)
        bump()
    }

    fun pop(platform: Any?) {
        if (platform == null) return
        val before = dialogs.getAndUpdate { open -> open.filterNot { it.platform === platform } }
        val gone = before.firstOrNull { it.platform === platform } ?: return
        gone.window.decorView.setDesktopAttached(false)
        bump()
        val pluginId = sessionPluginId.value
        if (before.size == 1 && !pluginId.isNullOrBlank()) onSessionDismissed?.invoke(pluginId)
    }

    fun pop(dialog: ShadowDialog) = pop(dialog.platform)

    fun isShowing(platform: Any?): Boolean = dialogs.value.any { it.platform === platform }

    fun stackEmptyAndFinished(): Boolean = sessionState.value == SessionState.Finished && dialogs.value.isEmpty()

    /** Closes every window, the top one first, telling each as the viewer's Back would. */
    fun closeAll() {
        for (open in dialogs.value.asReversed()) {
            when (val owner = open.platform) {
                is DialogInterface -> owner.dismiss()
                else -> open.window.contentParent.removeAllViews()
            }
            pop(open)
        }
    }

    fun requestRestart() {
        restartRequested.value = true
        bump()
    }

    fun bump() = version.update { it + 1 }

    fun dispatch(tag: String, block: () -> Unit) {
        DesktopMainThread.post {
            try {
                block()
            } finally {
                bump()
            }
        }
    }

    fun nextDialogId(): Long = dialogIds.incrementAndGet()

    fun toast(text: String) {
        toast.value = ToastEvent(text, System.nanoTime())
        bump()
    }
}

/** One open window: a dialog's, or the activity's when a plugin put something into it. */
class ShadowDialog @JvmOverloads constructor(
    /** The dialog or activity, which gets the touches and keys. */
    @JvmField val platform: DesktopWindowOwner,
    @JvmField val id: Long = ShadowUi.nextDialogId(),
) {
    val window: android.view.Window get() = platform.window

    /** Android's Back button. */
    fun back() {
        platform.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BACK))
        platform.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_BACK))
    }

    fun sameAs(other: Any?): Boolean = other is ShadowDialog && other.platform === platform
}
