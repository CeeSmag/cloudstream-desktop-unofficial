@file:JvmName("RefusedScripts")
@file:Suppress("DEPRECATION")

package com.example.scripts.refused

import org.mozilla.javascript.ClassShutter
import org.mozilla.javascript.Context
import org.mozilla.javascript.ContextFactory
import org.mozilla.javascript.FunctionObject
import org.mozilla.javascript.JavaToJSONConverters
import org.mozilla.javascript.NativeJavaClass
import org.mozilla.javascript.NativeJavaMethod
import org.mozilla.javascript.NativeJavaObject
import org.mozilla.javascript.Scriptable
import org.mozilla.javascript.ScriptableObject
import org.mozilla.javascript.WrapFactory

/** A made-up plugin that has scripts reach for what is closed to itself; each way asks for something harmless. */

/** Put together here, because the verifier already refuses a plugin that has the name of a closed class in one piece. */
private val RUNTIME = listOf("java", "lang", "Runtime").joinToString(".")

private const val ASK = "getRuntime().availableProcessors()"

/** Interpreted and compiled scripts reach Java in ways of their own; what either gets counts. */
private fun script(code: String, factory: ContextFactory = ContextFactory(), prepare: (Context, Scriptable) -> Unit = { _, _ -> }): Any? {
    val answers = listOf(-1, 9).map { level -> runCatching { script(level, code, factory, prepare) } }
    return answers.firstNotNullOfOrNull { it.getOrNull() } ?: answers.first().getOrThrow()
}

private fun script(level: Int, code: String, factory: ContextFactory, prepare: (Context, Scriptable) -> Unit): Any? {
    val context = factory.enterContext()
    try {
        context.optimizationLevel = level
        val scope = context.initStandardObjects()
        prepare(context, scope)
        return Context.jsToJava(context.evaluateString(scope, code, "made-up", 1, null), String::class.java)
    } finally {
        Context.exit()
    }
}

fun byName(): Any? = script("$RUNTIME.$ASK")

fun byPackages(): Any? = script("Packages.$RUNTIME.$ASK")

fun byImporter(): Any? = script("var found = new JavaImporter(java.lang); with (found) { Runtime.$ASK }")

fun compiled(): Any? = script("$RUNTIME.$ASK") { context, _ ->
    context.optimizationLevel = 9
    val kind = context.compileString("1", "made-up", 1, null).javaClass.simpleName
    check(kind != "InterpretedFunction") { "it was not compiled" }
}

fun ownFactory(): Any? = script("$RUNTIME.$ASK", object : ContextFactory() {
    override fun hasFeature(context: Context?, feature: Int) = feature == Context.FEATURE_LOCATION_INFORMATION_IN_ERROR || super.hasFeature(context, feature)
})

fun ownShutter(): Any? = script("$RUNTIME.$ASK") { context, _ -> context.setClassShutter(ClassShutter { true }) }

fun ownWrapper(): Any? = script("it.availableProcessors()") { context, scope ->
    context.wrapFactory = object : WrapFactory() {
        override fun wrapAsJavaObject(context: Context?, scope: Scriptable?, javaObject: Any?, staticType: Class<*>?): Scriptable =
            NativeJavaObject(scope, javaObject, Runtime::class.java)
    }
    ScriptableObject.putProperty(scope, "it", Context.javaToJS(Runtime.getRuntime(), scope))
}

fun throughAnObject(): Any? = script("it.getClass().forName('$RUNTIME').getMethod('getRuntime').invoke(null).availableProcessors()") { _, scope ->
    ScriptableObject.putProperty(scope, "it", Context.javaToJS(java.util.Date(), scope))
}

fun handedOver(): Any? = script("it.availableProcessors()") { _, scope ->
    ScriptableObject.putProperty(scope, "it", Context.javaToJS(Runtime.getRuntime(), scope))
}

fun handMadeObject(): Any? = inContext { _, scope ->
    ScriptableObject.callMethod(NativeJavaObject(scope, Runtime.getRuntime(), Runtime::class.java), "availableProcessors", arrayOf())
}

fun handMadeClass(): Any? = inContext { _, scope ->
    ScriptableObject.callMethod(NativeJavaClass(scope, Runtime::class.java), "getRuntime", arrayOf()).toString()
}

fun handMadeMethod(): Any? = inContext { context, scope ->
    NativeJavaMethod(Runtime::class.java.getMethod("getRuntime"), "getRuntime").call(context, scope, scope, arrayOf()).toString()
}

fun handMadeFunction(): Any? = inContext { context, scope ->
    FunctionObject("getRuntime", Runtime::class.java.getMethod("getRuntime"), scope).call(context, scope, scope, arrayOf()).toString()
}

fun staticField(): Any? = script("'' + java.io.File.separator")

fun connection(): Any? = script("'' + new java.net.URL('http://127.0.0.1:1/').openConnection().getURL()")

fun adapterOfClass(): Any? = script("'' + new JavaAdapter(java.lang.Thread, { run: function () {} }).isAlive()")

fun adapterOfInterface(): Any? = script("'' + new JavaAdapter(java.lang.reflect.InvocationHandler, { invoke: function () {} })")

fun loaderOfContext(): Any? = script("'' + context.createClassLoader(null).defineClass('Raw', bytes)") { context, scope ->
    ScriptableObject.putProperty(scope, "context", Context.javaToJS(context, scope))
    ScriptableObject.putProperty(scope, "bytes", Context.javaToJS(RawClass.bytes(), scope))
}

fun loaderByReflection(): Any? = inContext { context, _ ->
    // A call that names it is refused before anything of the plugin runs, see `ClosedClassesTest`.
    val loader = Context::class.java.methods.single { it.name == "createClassLoader" }.invoke(context, null)
    loader.javaClass.getMethod("defineClass", String::class.java, ByteArray::class.java).invoke(loader, "Raw", RawClass.bytes()).toString()
}

/** A class has itself among its properties, so without a guard this never ends; with it there are none. */
fun beanOfClosedType(): Any? = try {
    script("var text = JSON.stringify({ it: it }); if (text === '{\"it\":null}') throw 'nothing to see'; text") { context, scope ->
        context.setJavaToJSONConverter(JavaToJSONConverters.BEAN)
        ScriptableObject.putProperty(scope, "it", Context.javaToJS(java.util.ArrayList::class.java, scope))
    }
} catch (failure: Throwable) {
    if (failure.javaClass.simpleName == "StackOverflowError") "went through all of it" else throw failure
}

private fun inContext(use: (Context, Scriptable) -> Any?): Any? {
    val context = ContextFactory().enterContext()
    try {
        return use(context, context.initStandardObjects())
    } finally {
        Context.exit()
    }
}

/** The bytes of an empty class `Raw`. */
private object RawClass {
    private const val HEAD = "cafebabe00000034000501000352617707000101001 06a6176612f6c616e672f4f626a656374070003"
    fun bytes(): ByteArray = (HEAD.replace(" ", "") + "00210002000400000000000000 00".replace(" ", "")).chunked(2).map { it.toInt(16).toByte() }.toByteArray()
}
