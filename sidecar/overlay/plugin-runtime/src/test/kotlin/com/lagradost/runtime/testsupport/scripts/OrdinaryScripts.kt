@file:JvmName("OrdinaryScripts")
@file:Suppress("DEPRECATION")

package com.example.scripts.ordinary

import org.jsoup.Jsoup
import org.mozilla.javascript.ClassShutter
import org.mozilla.javascript.Context
import org.mozilla.javascript.ContextFactory
import org.mozilla.javascript.Function
import org.mozilla.javascript.NativeArray
import org.mozilla.javascript.NativeObject
import org.mozilla.javascript.RhinoException
import org.mozilla.javascript.Scriptable
import org.mozilla.javascript.ScriptableObject
import org.mozilla.javascript.WrappedException

/** A made-up plugin that uses scripts as plugins do: mostly to run a site's own packed JavaScript. */

private fun <T> script(level: Int = -1, use: (Context, ScriptableObject) -> T): T {
    val context = Context.enter()
    try {
        context.optimizationLevel = level
        return use(context, context.initStandardObjects())
    } finally {
        Context.exit()
    }
}

private fun Context.run(scope: Scriptable, code: String): Any? = evaluateString(scope, code, "made-up", 1, null)

private fun Scriptable.give(name: String, value: Any?) = ScriptableObject.putProperty(this, name, Context.javaToJS(value, this))

/** A packed script as sites use it; unpacked it says `var file="https://example.test/a.m3u8"`. */
private const val PACKED = "eval(function(p,a,c,k,e,d){e=function(c){return c};if(!''.replace(/^/,String)){while(c--){d[c]=k[c]||c}" +
    "k=[function(e){return d[e]}];e=function(){return'\\\\w+'};c=1};while(c--){if(k[c]){p=p.replace(new RegExp('\\\\b'+e(c)+'\\\\b','g'),k[c])}}return p}" +
    "('0 1=\"2://3.4/5.6\"',7,7,'var|file|https|example|test|a|m3u8'.split('|'),0,{}))"

fun textBack(): Boolean = script { context, scope -> Context.toString(context.run(scope, "'a' + [1, 2].join('-') + decodeURIComponent('%41')")) == "a1-2A" }

fun numbersBack(): Boolean = script { context, scope -> (context.run(scope, "0.5 + 41.5") as Number).toInt() == 42 && context.run(scope, "1 < 2") == true }

/** Compiled scripts run several times as fast as interpreted ones, and Rhino does not say when it cannot. */
fun compiledWhenAsked(): Boolean = listOf(-1, 0, 9).all { level ->
    script(level) { context, scope ->
        val script = context.compileString("var sum = 0; for (var i = 0; i < 10; i++) sum += i; sum", "made-up", 1, null)
        val isInterpreted = script.javaClass.simpleName == "InterpretedFunction"
        isInterpreted == (level < 0) && (script.exec(context, scope) as Number).toInt() == 45
    }
}

fun packedScript(): Boolean = listOf(-1, 0, 9).all { level ->
    script(level) { context, scope ->
        context.run(scope, PACKED)
        ScriptableObject.getProperty(scope, "file").toString() == "https://example.test/a.m3u8"
    }
}

fun objectBack(): Boolean = script { context, scope ->
    val found = context.run(scope, "({ url: 'https://example.test/', sizes: [720, 1080], more: { ok: true } })") as NativeObject
    val sizes = found["sizes"] as NativeArray
    found["url"] == "https://example.test/" && sizes.map { (it as Number).toInt() } == listOf(720, 1080) && (found["more"] as NativeObject)["ok"] == true
}

fun jsonBack(): Boolean = script { context, scope -> context.run(scope, "JSON.stringify({ a: [1, 'x', null], b: JSON.parse('{\"c\":2}').c })") == "{\"a\":[1,\"x\",null],\"b\":2}" }

fun functionCalled(): Boolean = script { context, scope ->
    context.run(scope, "function decode(text, by) { return text.split('').map(function (c) { return String.fromCharCode(c.charCodeAt(0) - by) }).join('') }")
    val decode = scope.get("decode", scope) as Function
    Context.toString(decode.call(context, scope, scope, arrayOf<Any>("ifmmp", 1))) == "hello"
}

fun safeScope(): Boolean {
    val context = Context.enter()
    try {
        context.setInterpretedMode(true)
        val scope = context.initSafeStandardObjects()
        return Context.toString(context.run(scope, "Math.max(1, 7) + typeof java")) == "7undefined"
    } finally {
        Context.exit()
    }
}

class Helper(val name: String) {
    @JvmField
    val version = 3
    fun decode(text: String): String = text.reversed()
    fun add(first: Int, second: Int): Int = first + second
    fun fail(): String = throw IllegalStateException("made up")
}

fun ownObjectHandedOver(): Boolean = script { context, scope ->
    scope.give("helper", Helper("mine"))
    Context.toString(context.run(scope, "helper.decode('cba') + helper.add(1, 2) + helper.name + helper.getName() + helper.version")) == "abc3minemine3"
}

fun ownObjectInCompiledScript(): Boolean = script(9) { context, scope ->
    scope.give("helper", Helper("mine"))
    Context.toString(context.run(scope, "var all = ''; for (var i = 0; i < 3; i++) all += helper.decode('ba' + i); all")) == "0ab1ab2ab"
}

fun textsListsAndMapsHandedOver(): Boolean = script { context, scope ->
    scope.give("text", "hello")
    scope.give("map", linkedMapOf("k" to "v"))
    scope.give("list", arrayListOf("a", "b"))
    scope.give("array", arrayOf("x", "y"))
    scope.give("number", 5)
    Context.toString(context.run(scope, "text.length + map.get('k') + list.size() + list.get(1) + array[1] + array.length + (number + 1)")) == "5v2by26"
}

fun lambdaHandedOver(): Boolean = script { context, scope ->
    val shout: (String) -> String = { it.uppercase() }
    scope.give("shout", shout)
    Context.toString(context.run(scope, "shout.invoke('hey')")) == "HEY"
}

fun documentHandedOver(): Boolean = script { context, scope ->
    scope.give("page", Jsoup.parse("<a href='/one'>One</a><a href='/two'>Two</a>"))
    Context.toString(context.run(scope, "'' + page.select('a').size() + page.select('a').get(1).attr('href')")) == "2/two"
}

class Sorter { fun sort(by: Comparator<String>): String = listOf("bb", "a", "ccc").sortedWith(by).joinToString("") }

fun scriptFunctionAsInterface(): Boolean = script { context, scope ->
    scope.give("sorter", Sorter())
    Context.toString(context.run(scope, "sorter.sort(function (one, other) { return other.length - one.length })")) == "cccbba"
}

fun scriptFunctionCalledOften(): Boolean = script { context, scope ->
    scope.give("sorter", Sorter())
    val code = "var asked = 0; for (var i = 0; i < 200; i++) sorter.sort(function (one, other) { asked++; return other.length - one.length }); asked"
    (context.run(scope, code) as Number).toInt() >= 400
}

fun javaTypesFromScript(): Boolean = script { context, scope ->
    val code = "var m = new java.util.HashMap(); m.put('a', java.lang.Integer.valueOf(4)); " +
        "m.get('a') + java.lang.String.format('%s!', ['x']) + new java.lang.StringBuilder('ab').reverse()"
    Context.toString(context.run(scope, code)) == "4x!ba"
}

class Host : ScriptableObject() {
    private var count = 0
    override fun getClassName() = "Host"
    fun jsConstructor(start: Int) { count = start }
    fun jsFunction_next(): Int = ++count
    fun jsGet_count(): Int = count
}

fun ownScriptClass(): Boolean = script { context, scope ->
    ScriptableObject.defineClass(scope, Host::class.java)
    Context.toString(context.run(scope, "var h = new Host(4); h.next(); h.next(); h.count")) == "6"
}

object Functions {
    @JvmStatic
    fun atob(text: String): String = String(java.util.Base64.getDecoder().decode(text))
}

fun ownFunctions(): Boolean = script { context, scope ->
    scope.defineFunctionProperties(arrayOf("atob"), Functions::class.java, ScriptableObject.DONTENUM)
    Context.toString(context.run(scope, "atob('aGk=')")) == "hi"
}

fun ownFactory(): Boolean = object : ContextFactory() {
    override fun hasFeature(context: Context?, feature: Int) = feature == Context.FEATURE_DYNAMIC_SCOPE || super.hasFeature(context, feature)
}.call { context -> Context.toString(context.run(context.initStandardObjects(), "'fine'")) } == "fine"

fun plainWrapping(): Boolean = script { context, scope ->
    context.wrapFactory.isJavaPrimitiveWrap = false
    scope.give("helper", Helper("mine"))
    context.run(scope, "helper.decode('ba') === 'ab'") == true
}

/** A shutter of the plugin's own that says no still says no; that is why the guards are not made of one. */
fun ownShutterHolds(): Boolean = script { context, scope ->
    context.setClassShutter(ClassShutter { false })
    scope.give("helper", "text")
    val text = Context.toString(context.run(scope, "helper + 1"))
    val refused = runCatching {
        scope.give("own", Helper("mine"))
        context.run(scope, "own.decode('ab')")
    }.exceptionOrNull()
    text == "text1" && refused is RhinoException
}

fun errorsComeBack(): Boolean = script { context, scope ->
    scope.give("helper", Helper("mine"))
    val failure = runCatching { context.run(scope, "helper.fail()") }.exceptionOrNull() as WrappedException
    failure.wrappedException.message == "made up" && Context.toString(context.run(scope, "try { helper.fail(); 'no' } catch (e) { 'caught' }")) == "caught"
}

fun objectsAsText(): Boolean = script { context, scope ->
    scope.give("list", arrayListOf(1, 2))
    Context.toString(context.run(scope, "'' + list")) == "[1, 2]"
}
