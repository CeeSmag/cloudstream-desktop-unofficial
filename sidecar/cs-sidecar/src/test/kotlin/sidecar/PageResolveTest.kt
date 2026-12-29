package sidecar

import com.lagradost.cloudstream3.network.PageResolveBackend
import com.lagradost.cloudstream3.network.PageResolveOutcome
import com.lagradost.cloudstream3.network.PageResolveSpec
import com.lagradost.cloudstream3.network.WebViewResolver
import com.lagradost.runtime.loader.stubs.PageResolve
import com.lagradost.runtime.loader.stubs.PageResolveExchangeFormat
import kotlinx.coroutines.runBlocking
import okhttp3.Request
import java.io.File
import java.nio.file.Files
import java.util.Base64
import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class PageResolveTest {
    private fun tempDir(prefix: String): File =
        Files.createTempDirectory(prefix).toFile()

    private fun writeAtomic(file: File, content: String) {
        val tmp = File(file.parentFile, "${file.nameWithoutExtension}.tmp")
        tmp.writeText(content, Charsets.UTF_8)
        if (!tmp.renameTo(file)) {
            file.writeText(content, Charsets.UTF_8)
            tmp.delete()
        }
    }

    /** Background fake verify helper that watches [dir] for `resolve-<id>.txt` and drives [onRequest]. */
    private fun withFakeApp(
        dir: File,
        onRequest: (id: String, text: String) -> Unit,
        block: () -> Unit,
    ) {
        val stop = AtomicBoolean(false)
        val seen = Collections.synchronizedSet(mutableSetOf<String>())
        val pool = Executors.newCachedThreadPool()
        val watcher = Thread {
            while (!stop.get()) {
                val files = dir.listFiles { _, name ->
                    name.startsWith("resolve-") && name.endsWith(".txt")
                }.orEmpty()
                for (file in files) {
                    val id = file.name.removePrefix("resolve-").removeSuffix(".txt")
                    if (id in seen) continue
                    val content = runCatching { file.readText() }.getOrNull() ?: continue
                    if (!seen.add(id)) continue
                    pool.submit { onRequest(id, content) }
                }
                Thread.sleep(15)
            }
        }.apply {
            isDaemon = true
            start()
        }
        try {
            block()
        } finally {
            stop.set(true)
            watcher.join(2_000)
            pool.shutdownNow()
        }
    }

    private fun waitForReply(dir: File, id: String, seq: Int, timeoutMs: Long = 5_000L): String {
        val replyFile = File(dir, "resolvereply-$id-$seq.txt")
        val deadline = System.currentTimeMillis() + timeoutMs
        while (System.currentTimeMillis() < deadline) {
            if (replyFile.isFile) {
                runCatching { replyFile.readText().trim() }.getOrNull()?.let { return it }
            }
            Thread.sleep(10)
        }
        error("timed out waiting for ${replyFile.name}")
    }

    @Test
    fun `interceptUrl match returns fixed request and additionalUrls respect continue and stop`() {
        val dir = tempDir("page-resolve-main")
        try {
            val seenReplies = Collections.synchronizedList(mutableListOf<String>())
            withFakeApp(
                dir,
                onRequest = { id, _ ->
                    // 0: script result
                    val b64 = Base64.getEncoder().encodeToString("step-one".toByteArray())
                    writeAtomic(File(dir, "resolveevent-$id-0.txt"), "kind=script\nvalue=$b64\n")
                    seenReplies.add(waitForReply(dir, id, 0))

                    // 1: first additional URL -> callback returns false (continue)
                    writeAtomic(
                        File(dir, "resolveevent-$id-1.txt"),
                        "kind=request\nmatched=additional\nmethod=GET\nurl=https://cdn.example/sub1.vtt\nheader=X-Sub: 1\n",
                    )
                    seenReplies.add(waitForReply(dir, id, 1))

                    // 2: second script result
                    val b64Two = Base64.getEncoder().encodeToString("step-two".toByteArray())
                    writeAtomic(File(dir, "resolveevent-$id-2.txt"), "kind=script\nvalue=$b64Two\n")
                    seenReplies.add(waitForReply(dir, id, 2))

                    // 3: interceptUrl match -> sidecar replies stop
                    writeAtomic(
                        File(dir, "resolveevent-$id-3.txt"),
                        "kind=request\nmatched=intercept\nmethod=GET\nurl=https://cdn.example/master.m3u8\nheader=Referer: https://embed.example/\n",
                    )
                    seenReplies.add(waitForReply(dir, id, 3))

                    writeAtomic(
                        File(dir, "resolveresult-$id.txt"),
                        "ok=true\ngone=false\nuserAgent=TestBrowser/1.0\n",
                    )
                },
            ) {
                val scripts = Collections.synchronizedList(mutableListOf<String>())
                val spec = PageResolveSpec(
                    request = Request.Builder().url("https://embed.example/watch").build(),
                    interceptUrl = Regex("""\.m3u8""", RegexOption.IGNORE_CASE),
                    additionalUrls = listOf(Regex("""\.vtt""")),
                    userAgent = null,
                    useOkhttp = true,
                    script = "document.title",
                    scriptCallback = { scripts.add(it) },
                    timeoutMs = 10_000L,
                )
                val outcome = runBlocking { PageResolve.resolve(spec, dir) { false } }
                assertEquals("https://cdn.example/master.m3u8", outcome.fixedRequest?.url?.toString())
                assertEquals(1, outcome.extraRequests.size)
                assertEquals("https://cdn.example/sub1.vtt", outcome.extraRequests[0].url.toString())
                assertEquals("1", outcome.extraRequests[0].header("X-Sub"))
                assertEquals("TestBrowser/1.0", outcome.userAgent)
                assertEquals(listOf("step-one", "step-two"), scripts)
                assertEquals(
                    listOf("action=continue", "action=continue", "action=continue", "action=stop"),
                    seenReplies,
                )
            }
            assertTrue(dir.listFiles().orEmpty().isEmpty(), "exchange files must be cleaned up")
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun `requestCallBack returning true on additionalUrl sends stop and destroys early`() {
        val dir = tempDir("page-resolve-stop")
        try {
            val replyReceived = AtomicReference<String?>(null)
            withFakeApp(
                dir,
                onRequest = { id, _ ->
                    writeAtomic(
                        File(dir, "resolveevent-$id-0.txt"),
                        "kind=request\nmatched=additional\nmethod=GET\nurl=https://cdn.example/early.m3u8\n",
                    )
                    val reply = waitForReply(dir, id, 0)
                    replyReceived.set(reply)
                    writeAtomic(File(dir, "resolveresult-$id.txt"), "ok=true\ngone=false\n")
                },
            ) {
                val spec = PageResolveSpec(
                    request = Request.Builder().url("https://embed.example/p").build(),
                    interceptUrl = Regex("""never-matches"""),
                    additionalUrls = listOf(Regex("""early\.m3u8""")),
                    userAgent = null,
                    useOkhttp = false,
                    script = null,
                    scriptCallback = null,
                    timeoutMs = 10_000L,
                )
                val outcome = runBlocking { PageResolve.resolve(spec, dir) { true } }
                assertNull(outcome.fixedRequest)
                assertEquals(1, outcome.extraRequests.size)
                assertEquals("action=stop", replyReceived.get())
            }
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun `timeout returns collected extras and gone returns empty`() {
        val dir = tempDir("page-resolve-timeout-gone")
        try {
            withFakeApp(
                dir,
                onRequest = { id, text ->
                    if (text.contains("gone-case")) {
                        writeAtomic(
                            File(dir, "resolveresult-$id.txt"),
                            "ok=false\ngone=true\nreason=WebView2 missing\n",
                        )
                    } else {
                        // Emit one extra event, then never write resolveresult to trigger timeout.
                        writeAtomic(File(dir, "resolveopen-$id.txt"), "")
                        writeAtomic(
                            File(dir, "resolveevent-$id-0.txt"),
                            "kind=request\nmatched=additional\nmethod=GET\nurl=https://cdn.example/partial.vtt\n",
                        )
                        waitForReply(dir, id, 0)
                    }
                },
            ) {
                val goneSpec = PageResolveSpec(
                    request = Request.Builder().url("https://embed.example/gone-case").build(),
                    interceptUrl = Regex("""\.m3u8"""),
                    additionalUrls = emptyList(),
                    userAgent = null,
                    useOkhttp = false,
                    script = null,
                    scriptCallback = null,
                    timeoutMs = 5_000L,
                )
                val gone = runBlocking { PageResolve.resolve(goneSpec, dir) { false } }
                assertNull(gone.fixedRequest)
                assertTrue(gone.extraRequests.isEmpty())

                val timeoutSpec = PageResolveSpec(
                    request = Request.Builder().url("https://embed.example/slow-case").build(),
                    interceptUrl = Regex("""\.m3u8"""),
                    additionalUrls = listOf(Regex("""partial\.vtt""")),
                    userAgent = null,
                    useOkhttp = false,
                    script = null,
                    scriptCallback = null,
                    timeoutMs = 1_000L,
                )
                val timedOut = runBlocking { PageResolve.resolve(timeoutSpec, dir) { false } }
                assertNull(timedOut.fixedRequest)
                assertEquals(1, timedOut.extraRequests.size)
                assertEquals("https://cdn.example/partial.vtt", timedOut.extraRequests[0].url.toString())
            }
        } finally {
            dir.deleteRecursively()
        }
    }

    /** The helper opens a page at a time: the second one waits longer than its plugin gave it. */
    @Test
    fun `waiting for a free window does not eat the page's own time`() {
        val dir = tempDir("page-resolve-waits")
        try {
            withFakeApp(
                dir,
                onRequest = { id, _ ->
                    Thread.sleep(4_500) // past the plugin's 1 s and the grace
                    writeAtomic(File(dir, "resolveopen-$id.txt"), "")
                    Thread.sleep(500)
                    writeAtomic(
                        File(dir, "resolveresult-$id.txt"),
                        "ok=true\ngone=false\nurl=https://cdn.example/late.m3u8\nmethod=GET\n",
                    )
                },
            ) {
                val spec = PageResolveSpec(
                    request = Request.Builder().url("https://embed.example/waits").build(),
                    interceptUrl = Regex("""\.m3u8"""),
                    additionalUrls = emptyList(),
                    userAgent = null,
                    useOkhttp = false,
                    script = null,
                    scriptCallback = null,
                    timeoutMs = 1_000L,
                )
                val outcome = runBlocking { PageResolve.resolve(spec, dir) { false } }
                assertEquals("https://cdn.example/late.m3u8", outcome.fixedRequest?.url?.toString())
            }
            assertTrue(dir.listFiles().orEmpty().isEmpty(), "exchange files must be cleaned up")
        } finally {
            dir.deleteRecursively()
        }
    }

    /** Losing the final answer loses the video that was found. */
    @Test
    fun `an answer that cannot be opened yet is read at a later look`() {
        val dir = tempDir("page-resolve-held")
        try {
            withFakeApp(
                dir,
                onRequest = { id, _ ->
                    val ready = File(dir, "held.tmp")
                    ready.writeText("ok=true\ngone=false\nurl=https://cdn.example/held.m3u8\nmethod=GET\n")
                    putInPlaceHeld(ready, File(dir, "resolveresult-$id.txt"), 300)
                },
            ) {
                val spec = PageResolveSpec(
                    request = Request.Builder().url("https://embed.example/held").build(),
                    interceptUrl = Regex("""\.m3u8"""),
                    additionalUrls = emptyList(),
                    userAgent = null,
                    useOkhttp = false,
                    script = null,
                    scriptCallback = null,
                    timeoutMs = 5_000L,
                )
                val outcome = runBlocking { PageResolve.resolve(spec, dir) { false } }
                assertEquals("https://cdn.example/held.m3u8", outcome.fixedRequest?.url?.toString())
            }
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun `installBackend is set-once and updates webViewUserAgent`() {
        val dir = tempDir("page-resolve-backend")
        val firstInstalled = WebViewResolver.installBackend(
            PageResolveBackend { spec, _ ->
                PageResolveOutcome(
                    fixedRequest = Request.Builder().url("https://resolved.example/video.m3u8").build(),
                    extraRequests = emptyList(),
                    userAgent = "DesktopResolver/99",
                )
            },
        )
        // Whether this test ran first or after another test installed a backend, a second install
        // must always return false so plugins cannot hijack the backend.
        val secondInstalled = WebViewResolver.installBackend(
            PageResolveBackend { _, _ -> PageResolveOutcome(null, emptyList()) },
        )
        assertFalse(secondInstalled, "backend install must be set-once")
        if (firstInstalled) {
            val resolver = WebViewResolver(Regex("""\.m3u8"""))
            val (fixed, extras) = runBlocking {
                resolver.resolveUsingWebView("https://embed.example/page")
            }
            assertEquals("https://resolved.example/video.m3u8", fixed?.url?.toString())
            assertTrue(extras.isEmpty())
            assertEquals("DesktopResolver/99", WebViewResolver.webViewUserAgent)
        }
        dir.deleteRecursively()
    }

    @Test
    fun `race 12 concurrent resolves never cross events or answers`() {
        val dir = tempDir("page-resolve-race")
        val pool = Executors.newFixedThreadPool(12)
        try {
            withFakeApp(
                dir,
                onRequest = { id, text ->
                    val tag = text.lines()
                        .firstOrNull { it.startsWith("url=") }
                        ?.substringAfterLast("/")
                        ?: "missing"
                    val scriptB64 = Base64.getEncoder().encodeToString("js-$tag".toByteArray())
                    writeAtomic(File(dir, "resolveevent-$id-0.txt"), "kind=script\nvalue=$scriptB64\n")
                    waitForReply(dir, id, 0)
                    writeAtomic(
                        File(dir, "resolveevent-$id-1.txt"),
                        "kind=request\nmatched=additional\nmethod=GET\nurl=https://cdn.example/extra/$tag.vtt\n",
                    )
                    waitForReply(dir, id, 1)
                    writeAtomic(
                        File(dir, "resolveresult-$id.txt"),
                        "ok=true\ngone=false\nurl=https://cdn.example/stream/$tag.m3u8\nmethod=GET\n",
                    )
                },
            ) {
                val start = CountDownLatch(1)
                val done = CountDownLatch(12)
                val failure = AtomicReference<Throwable?>(null)
                repeat(12) { idx ->
                    pool.submit {
                        try {
                            start.await()
                            repeat(3) { round ->
                                val tag = "t$idx-r$round"
                                val scripts = mutableListOf<String>()
                                val spec = PageResolveSpec(
                                    request = Request.Builder().url("https://embed.example/$tag").build(),
                                    interceptUrl = Regex("""\.m3u8"""),
                                    additionalUrls = listOf(Regex("""\.vtt""")),
                                    userAgent = null,
                                    useOkhttp = false,
                                    script = "1",
                                    scriptCallback = { scripts.add(it) },
                                    timeoutMs = 10_000L,
                                )
                                val outcome = runBlocking { PageResolve.resolve(spec, dir) { false } }
                                assertEquals("https://cdn.example/stream/$tag.m3u8", outcome.fixedRequest?.url?.toString())
                                assertEquals(1, outcome.extraRequests.size)
                                assertEquals("https://cdn.example/extra/$tag.vtt", outcome.extraRequests[0].url.toString())
                                assertEquals(listOf("js-$tag"), scripts)
                            }
                        } catch (t: Throwable) {
                            failure.compareAndSet(null, t)
                        } finally {
                            done.countDown()
                        }
                    }
                }
                start.countDown()
                assertTrue(done.await(30, TimeUnit.SECONDS), "12-thread resolve race hung")
                failure.get()?.let { throw it }
            }
            assertEquals(
                "(?i)abc",
                PageResolveExchangeFormat.encodeRegex(Regex("abc", RegexOption.IGNORE_CASE)),
            )
            assertNotNull(PageResolveExchangeFormat.buildOkHttpRequest("GET", "https://a.example/b", emptyMap()))
        } finally {
            pool.shutdownNow()
            dir.deleteRecursively()
        }
    }
}
