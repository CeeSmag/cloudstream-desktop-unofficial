package com.lagradost.runtime.loader

/**
 * Marker written into transformed plugin JARs as `META-INF/shadowui.version`.
 * [ExtensionLoader] only reuses a cached `*-jvm.jar` when this exact value is present,
 * so bumping it forces a re-transpile + [PluginBytecodeTransformer] pass.
 *
 * History: 4 = raw-socket and Thread remap; 5 = member-guarded `InetAddress` calls
 * ([GuardedCallRewriter]); 6 = WebView/MotionEvent/Fragment/BottomSheet stubs replace previously
 * neutralised calls; 7 = OkHttp-backed `URLStub` + member-guarded `URLConnection` hierarchy;
 * 8 = Canvas.save()I/drawPath, Dialog(Context, int), Path, UiModeManager, LayerDrawable, SystemClock;
 * 9 = Compose Multiplatform Desktop + Android-Compose bridges (ComposeView, LocalContext,
 * AndroidAlertDialog, AndroidView) + ClipboardManager/ClipData so Compose settings calls survive;
 * 10 = `InetSocketAddress` / `SocketAddress` remapped to address-only stubs;
 * 11 = Android's own layout rules, widgets and resources for plugin settings, so calls that were
 * neutralised before are kept, and Compose key events are bridged ([ComposeKeyCalls]);
 * 12 = Kotlin reflection is guarded like `java.lang.reflect` (`KotlinReflectionPolicy`,
 * [CheckedReferenceVisitor]); method handles get the stand-ins of calls ([HandleBridges]); files are
 * checked where they are used ([FileCallRewriter]);
 * 13 = changes of security providers, defaults, streams and foreign loggers go to stand-ins.
 */
object ShadowUiTransform {
    /** Keep in sync with what [PluginBytecodeTransformer] writes after a successful transform. */
    const val VERSION: String = "13"
}
