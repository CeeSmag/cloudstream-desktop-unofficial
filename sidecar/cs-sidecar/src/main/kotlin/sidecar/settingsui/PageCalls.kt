package sidecar.settingsui

import android.os.DesktopMainThread
import android.webkit.JavascriptInterface
import com.fasterxml.jackson.databind.JsonNode
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Method
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * Calls of a page to the objects the plugin gave it (`addJavascriptInterface`). As on Android they
 * run one after the other on a thread of their own, and only methods that are marked for it can be
 * called. What they return does not reach the page.
 */
internal class PageCalls : AutoCloseable {
    private val bridge: ExecutorService = Executors.newSingleThreadExecutor { work ->
        Thread(work, "JavaBridge").apply { isDaemon = true }
    }

    fun call(target: Any, name: String, arguments: List<JsonNode>) {
        val method = methodsOf(target).firstOrNull { it.name == name && it.parameterCount == arguments.size } ?: return
        bridge.execute {
            try {
                val given = method.parameterTypes.zip(arguments) { type, value -> valueFor(type, value) }
                method.invoke(target, *given.toTypedArray())
            } catch (mistake: InvocationTargetException) {
                DesktopMainThread.log(mistake.targetException)
            } catch (mistake: ReflectiveOperationException) {
                DesktopMainThread.log(mistake)
            }
        }
    }

    override fun close() {
        bridge.shutdown()
    }

    companion object {
        fun methodsOf(target: Any): List<Method> = target.javaClass.methods
            .filter { it.isAnnotationPresent(JavascriptInterface::class.java) }
            .onEach { it.isAccessible = true }

        private fun valueFor(type: Class<*>, value: JsonNode): Any? = when (type) {
            String::class.java -> if (value.isNull) null else value.asText()
            Boolean::class.javaPrimitiveType -> value.asBoolean()
            Int::class.javaPrimitiveType -> value.asInt()
            Long::class.javaPrimitiveType -> value.asLong()
            Short::class.javaPrimitiveType -> value.asInt().toShort()
            Byte::class.javaPrimitiveType -> value.asInt().toByte()
            Char::class.javaPrimitiveType -> value.asInt().toChar()
            Float::class.javaPrimitiveType -> value.asDouble().toFloat()
            Double::class.javaPrimitiveType -> value.asDouble()
            // Android hands over no other kind of object either.
            else -> null
        }
    }
}
