package sidecar

import com.lagradost.runtime.loader.stubs.BrowserFetch
import com.lagradost.runtime.loader.stubs.CloudflareExchangeFormat.Source
import com.lagradost.runtime.loader.stubs.CloudflareSolver
import com.sun.net.httpserver.Headers
import com.sun.net.httpserver.HttpExchange
import com.sun.net.httpserver.HttpServer
import okhttp3.Dns
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.File
import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Proxy
import java.nio.file.Files
import java.util.Base64
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

/**
 * A site that moved: `old.test` has a Cloudflare check and, behind it, sends everybody on to `new.test`, which may have
 * a check of its own. OkHttp follows that by itself, so the answer to a request for the old address comes from the new
 * one. A check in it is the new site's: it says nothing about the pass of the old one.
 *
 * The sites are local servers, one port each, under made-up names that OkHttp resolves to this computer; redirects and
 * the clearance per hop are the real ones, as in the plugins' clients.
 */
class CloudflareAfterRedirectTest {
    private lateinit var exchange: File
    private val sites = CopyOnWriteArrayList<Site>()
    private val apps = CopyOnWriteArrayList<App>()
    private val clients = CopyOnWriteArrayList<OkHttpClient>()
    private val serverThreads = Executors.newCachedThreadPool { work -> Thread(work).apply { isDaemon = true } }

    @BeforeTest
    fun setUp() {
        exchange = Files.createTempDirectory("cs_cf_moved").toFile()
        CloudflareSolver.reset()
        CloudflareSolver.exchangeDir = exchange
        CloudflareSolver.solveTimeoutMs = 10_000
        CloudflareSolver.declineMemoryMs = 60_000
        CloudflareSolver.heartbeatMs = 10_000
        BrowserFetch.timeoutMs = 3_000
    }

    @AfterTest
    fun tearDown() {
        apps.forEach { it.stop() }
        sites.forEach { it.stop() }
        serverThreads.shutdownNow()
        CloudflareSolver.exchangeDir = null
        CloudflareSolver.reset()
        exchange.deleteRecursively()
    }

    /** One request as a site got it. */
    private class Received(val method: String, val path: String, val headers: Headers, val body: String) {
        val cookie: String get() = headers.getFirst("Cookie").orEmpty()
    }

    /**
     * A made-up site. It challenges a request without its [pass] (null: it has no check), and any request for one of
     * [closed]. Behind that [leadsTo] says where a path is sent on to, with [status]; null means it has the page.
     */
    private inner class Site(
        val host: String,
        private val pass: String?,
        private val status: Int = 302,
        private val closed: Set<String> = emptySet(),
        private val beforeAnswer: (Received) -> Unit = {},
        private val leadsTo: (String) -> String? = { null },
    ) {
        val received = CopyOnWriteArrayList<Received>()
        private val server = HttpServer.create(InetSocketAddress(InetAddress.getLoopbackAddress(), 0), 0).apply {
            executor = serverThreads
            createContext("/") { answer(it) }
            start()
        }
        val address = "http://$host:${server.address.port}"

        init {
            sites.add(this)
        }

        private fun answer(exchange: HttpExchange) {
            val body = exchange.requestBody.readBytes().decodeToString()
            val request = Received(exchange.requestMethod, exchange.requestURI.path, exchange.requestHeaders, body)
            received.add(request)
            beforeAnswer(request)
            exchange.responseHeaders.set("server", "cloudflare")
            val hasPass = pass == null || request.cookie.split("; ").contains("cf_clearance=$pass")
            val target = leadsTo(request.path)
            when {
                !hasPass || request.path in closed -> {
                    exchange.responseHeaders.set("cf-mitigated", "challenge")
                    exchange.send(403, "Just a moment...")
                }
                target != null -> {
                    exchange.responseHeaders.set("Location", target)
                    exchange.send(status, "moved")
                }
                else -> exchange.send(200, "$host has ${request.path}")
            }
        }

        private fun HttpExchange.send(code: Int, text: String) {
            val bytes = text.toByteArray()
            sendResponseHeaders(code, bytes.size.toLong())
            responseBody.use { it.write(bytes) }
        }

        fun stop() = server.stop(0)
    }

    /**
     * The app: its answers to checks and to browser fetches by host, each used in turn (the last one for every later
     * question), after [delayMs]. A site it was given no answer for is refused.
     */
    private inner class App(
        private val checks: Map<String, List<String>>,
        private val fetches: Map<String, List<String>> = emptyMap(),
        private val delayMs: Long = 0,
    ) {
        /** Every question, in the order they were answered: the host with the text of its file. */
        val asked = CopyOnWriteArrayList<Pair<String, String>>()

        /** The hosts whose window made a request. */
        val fetched = CopyOnWriteArrayList<String>()
        val askedHosts: List<String> get() = asked.map { it.first }
        private val handled = mutableSetOf<String>()

        @Volatile private var stopped = false
        private val worker = thread(isDaemon = true) {
            while (!stopped) {
                exchange.listFiles()?.filter { it.extension == "txt" }?.forEach { answer(it) }
                Thread.sleep(10)
            }
        }

        init {
            apps.add(this)
        }

        private fun answer(file: File) {
            val isCheck = file.name.startsWith("request-")
            if (!isCheck && !file.name.startsWith("fetch-") || file.name in handled) return
            // Windows refuses a file while its rename still has it open: like the app, look again a moment later.
            val text = runCatching { file.readText() }.getOrNull() ?: return
            handled.add(file.name)
            val host = text.lines().first { it.startsWith("host=") }.removePrefix("host=")
            if (isCheck) asked.add(host to text) else fetched.add(host)
            val answers = (if (isCheck) checks else fetches)[host] ?: listOf("ok=false\nreason=nobody expected $host\n")
            val turn = (if (isCheck) askedHosts else fetched).count { it == host } - 1
            Thread.sleep(delayMs)
            val name = if (isCheck) file.name.replaceFirst("request-", "result-") else file.name.replaceFirst("fetch-", "fetchresult-")
            val partial = File(exchange, "$name.part")
            partial.writeText(answers[minOf(turn, answers.size - 1)])
            check(partial.renameTo(File(exchange, name)))
        }

        fun stop() {
            stopped = true
            worker.join(2_000)
        }
    }

    private fun fresh(pass: String) = "ok=true\nuserAgent=Agent/9\ncookie=cf_clearance=$pass\n"

    private fun saved(id: String, pass: String) = "ok=true\nuserAgent=Agent/9\nsource=saved\npass=$id\ncookie=cf_clearance=$pass\n"

    private val noWindow = "ok=false\ngone=true\nreason=no window\n"
    private val fromTheWindow = "ok=true\nstatus=200\nbody=" + Base64.getEncoder().encodeToString("from the window".toByteArray()) + "\n"

    /** A plugin's client (URLStub adds the same two interceptors in the same places), with names of its own. */
    private fun client(limitMs: Long = 0): OkHttpClient = OkHttpClient.Builder()
        .dns(object : Dns {
            override fun lookup(hostname: String) = listOf(InetAddress.getLoopbackAddress())
        })
        .proxy(Proxy.NO_PROXY)
        .callTimeout(limitMs, TimeUnit.MILLISECONDS)
        .addInterceptor(CloudflareSolver.interceptor)
        .addNetworkInterceptor(CloudflareSolver.clearanceScope)
        .build().also { clients.add(it) }

    private fun OkHttpClient.get(address: String): String = newCall(Request.Builder().url(address).build()).execute().use {
        assertEquals(200, it.code)
        it.body.string()
    }

    private fun livePass(site: Site) = CloudflareSolver.clearanceFor(site.address.toHttpUrl())

    /** The old site let the request in: its pass is as it was, and nothing was made of it. */
    private fun assertOldPassIsLeftAlone(app: App, old: Site, pass: String = "old-ok") {
        assertEquals(mapOf("cf_clearance" to pass), livePass(old)?.cookies, "the old site's pass is kept")
        assertTrue(app.asked.none { (_, text) -> "rejected=" in text || "need=browser" in text }, "${app.asked}")
        assertEquals(emptyList<String>(), app.fetched.toList(), "no site is left to the browser window")
    }

    /** An answer that is not closed keeps its connection for ever. */
    private fun assertNothingIsHeld() = clients.forEach {
        assertEquals(it.connectionPool.connectionCount(), it.connectionPool.idleConnectionCount(), "a connection is still held")
    }

    /** What the solver writes to the log while [work] runs. */
    private fun logOf(work: () -> Unit): List<String> {
        val captured = java.io.ByteArrayOutputStream()
        val original = System.err
        System.setErr(java.io.PrintStream(captured, true))
        try {
            work()
        } finally {
            System.setErr(original)
        }
        return captured.toString().lines().filter { it.startsWith("[cloudflare] ") }
    }

    // --- The check behind the check. ---

    @Test
    fun `a new site's check does not cost the old one its fresh pass, and the new one is asked for`() {
        val new = Site("new.test", "new-ok")
        val old = Site("old.test", "old-ok") { path -> new.address + path }
        val app = App(mapOf("old.test" to listOf(fresh("old-ok")), "new.test" to listOf(fresh("new-ok"))))
        val client = client()
        assertEquals("new.test has /title", client.get("${old.address}/title"))
        assertEquals(listOf("old.test", "new.test"), app.askedHosts)
        assertTrue("url=${new.address}/title" in app.asked[1].second.lines(), app.asked[1].second)
        assertOldPassIsLeftAlone(app, old)
        assertEquals("new.test has /next", client.get("${old.address}/next"), "both passes are used from now on")
        assertEquals(2, app.asked.size, "nobody is asked again")
        assertNothingIsHeld()
    }

    @Test
    fun `a new site's check does not make the old one's saved pass a refused one`() {
        val new = Site("new.test", "new-ok")
        val old = Site("old.test", "old-ok") { path -> new.address + path }
        val app = App(mapOf("old.test" to listOf(saved("r1-1", "old-ok")), "new.test" to listOf(fresh("new-ok"))))
        assertEquals("new.test has /title", client().get("${old.address}/title"))
        assertEquals(listOf("old.test", "new.test"), app.askedHosts)
        assertOldPassIsLeftAlone(app, old)
        assertEquals(Source.SAVED to "r1-1", livePass(old)?.let { it.source to it.passId })
        assertNothingIsHeld()
    }

    @Test
    fun `a new site without a check just answers`() {
        val new = Site("new.test", pass = null)
        val old = Site("old.test", "old-ok") { path -> new.address + path }
        val app = App(mapOf("old.test" to listOf(fresh("old-ok"))))
        val log = logOf { assertEquals("new.test has /title", client().get("${old.address}/title")) }
        assertEquals(listOf("old.test"), app.askedHosts)
        assertOldPassIsLeftAlone(app, old)
        assertTrue(
            "[cloudflare] INFO retried request to old.test with the verification cookies: sent on to new.test, " +
                "which answered status 200, server=cloudflare, cf-mitigated=null; old.test accepted them" in log,
            "$log",
        )
        assertNothingIsHeld()
    }

    @Test
    fun `a new site's saved pass opens it, and one it refuses is named for it alone`() {
        val new = Site("new.test", "new-ok")
        val old = Site("old.test", "old-ok") { path -> new.address + path }
        val app = App(
            mapOf("old.test" to listOf(fresh("old-ok")), "new.test" to listOf(saved("r2-1", "stale"), saved("r2-2", "new-ok"))),
        )
        assertEquals("new.test has /title", client().get("${old.address}/title"))
        assertEquals(listOf("old.test", "new.test", "new.test"), app.askedHosts)
        assertEquals(listOf(false, false, true), app.asked.map { (_, text) -> "rejected=r2-1" in text.lines() })
        assertEquals("r2-2", livePass(new)?.passId)
        assertEquals(mapOf("cf_clearance" to "old-ok"), livePass(old)?.cookies)
        assertNothingIsHeld()
    }

    @Test
    fun `a new site that was verified before lets the request in at once`() {
        val new = Site("new.test", "new-ok")
        val old = Site("old.test", "old-ok") { path -> new.address + path }
        val app = App(mapOf("old.test" to listOf(fresh("old-ok")), "new.test" to listOf(fresh("new-ok"))))
        val client = client()
        client.get("${new.address}/before")
        assertEquals("new.test has /title", client.get("${old.address}/title"))
        assertEquals(listOf("new.test", "old.test"), app.askedHosts)
        assertOldPassIsLeftAlone(app, old)
    }

    @Test
    fun `a new site that only the browser window gets into is reached through its own window`() {
        val new = Site("new.test", pass = "no cookie opens it")
        val old = Site("old.test", "old-ok") { path -> new.address + path }
        val app = App(
            mapOf("old.test" to listOf(fresh("old-ok")), "new.test" to listOf("ok=true\nuserAgent=Agent/9\ntransport=browser\n")),
            mapOf("new.test" to listOf(fromTheWindow)),
        )
        val client = client()
        assertEquals("from the window", client.get("${new.address}/before"))
        assertEquals("from the window", client.get("${old.address}/title"))
        assertEquals(listOf("new.test", "old.test"), app.askedHosts, "the new site is not asked for again")
        assertEquals(listOf("new.test", "new.test"), app.fetched.toList())
        assertEquals(mapOf("cf_clearance" to "old-ok"), livePass(old)?.cookies)
        assertNothingIsHeld()
    }

    @Test
    fun `a site that refuses its own fresh pass after a redirect of its own goes to its window as before`() {
        val site = Site("site.test", "site-ok", closed = setOf("/title/")) { path -> if (path == "/title") "/title/" else null }
        val app = App(mapOf("site.test" to listOf(fresh("site-ok"))), mapOf("site.test" to listOf(fromTheWindow)))
        val log = logOf { assertEquals("from the window", client().get("${site.address}/title")) }
        assertEquals(listOf("site.test"), app.askedHosts)
        assertEquals(listOf("site.test"), app.fetched.toList())
        assertNull(livePass(site))
        assertTrue(
            "[cloudflare] WARN site.test did not accept the verification cookies over this connection (status 403, " +
                "server=cloudflare, cf-mitigated=challenge); from now on its requests are made by the browser window" in log,
            "$log",
        )
        assertNothingIsHeld()
    }

    // --- Every chain of such sites ends. ---

    /** `old.test` and `new.test`, sending each other a request that `old.test` then refuses although it has its pass. */
    private fun sitesInTurns(): Pair<Site, Site> {
        lateinit var old: Site
        val new = Site("new.test", "new-ok") { old.address + "/back" }
        old = Site("old.test", "old-ok", closed = setOf("/back")) { path -> new.address + path }
        return old to new
    }

    @Test
    fun `sites that send and challenge in turns ask the viewer once each, then the refusing one's window takes over`() {
        val (old, new) = sitesInTurns()
        val app = App(
            mapOf("old.test" to listOf(fresh("old-ok")), "new.test" to listOf(fresh("new-ok"))),
            mapOf("old.test" to listOf(fromTheWindow)),
        )
        assertEquals("from the window", client().get("${old.address}/title"))
        assertEquals(listOf("old.test", "new.test"), app.askedHosts)
        assertEquals(listOf("old.test"), app.fetched.toList())
        assertEquals(mapOf("cf_clearance" to "new-ok"), livePass(new)?.cookies, "the new site refused nothing")
        assertNothingIsHeld()
    }

    @Test
    fun `sites in turns that no window gets into fail, and are left alone for a while`() {
        val (old, _) = sitesInTurns()
        val app = App(
            mapOf("old.test" to listOf(fresh("old-ok")), "new.test" to listOf(fresh("new-ok"))),
            mapOf("old.test" to listOf(noWindow)),
        )
        val client = client()
        val failure = assertFailsWith<IOException> { client.get("${old.address}/title") }
        assertTrue("old.test cannot be reached" in failure.message.orEmpty(), failure.message)
        assertEquals(listOf("old.test", "new.test", "old.test"), app.askedHosts, "the last one is for the missing window")
        val again = assertFailsWith<IOException> { client.get("${old.address}/title") }
        assertTrue("old.test cannot be reached" in again.message.orEmpty(), again.message)
        assertEquals(3, app.asked.size, "the viewer is not asked again")
        assertNothingIsHeld()
    }

    @Test
    fun `sites in turns end too while the app has saved passes for them, and when time stands still`() {
        val (old, _) = sitesInTurns()
        val saves = App(
            mapOf("old.test" to (1..40).map { saved("r1-$it", "old-ok") }, "new.test" to (1..40).map { saved("r2-$it", "new-ok") }),
        )
        assertFailsWith<IOException> { client().get("${old.address}/title") }
        assertTrue(saves.asked.size <= 12, "${saves.askedHosts}")
        saves.stop()
        CloudflareSolver.reset()
        CloudflareSolver.clock = { 1_000L } // an answer is never older than the request it is for
        val app = App(
            mapOf("old.test" to listOf(fresh("old-ok")), "new.test" to listOf(fresh("new-ok"))),
            mapOf("old.test" to listOf(noWindow)),
        )
        assertFailsWith<IOException> { client().get("${old.address}/title") }
        assertTrue(app.asked.size <= 4, "${app.askedHosts}")
        assertNothingIsHeld()
    }

    @Test
    fun `a long row of sites with checks is given up on, but the passes are kept and lead further the next time`() {
        val last = Site("hop8.test", "ok-8")
        val row = (7 downTo 1).runningFold(last) { next, n -> Site("hop$n.test", "ok-$n") { path -> next.address + path } }
        val app = App((1..8).associate { "hop$it.test" to listOf(fresh("ok-$it")) })
        val client = client()
        val first = row.last()
        val failure = assertFailsWith<IOException> { client.get("${first.address}/title") }
        assertTrue("too many redirects" in failure.message.orEmpty(), failure.message)
        assertEquals((1..6).map { "hop$it.test" }, app.askedHosts, "each site is asked for once, up to the limit")
        assertNothingIsHeld()
        assertEquals("hop8.test has /title", client.get("${first.address}/title"))
        assertEquals((1..8).map { "hop$it.test" }, app.askedHosts, "the first six are not asked for again")
        assertNothingIsHeld()
    }

    // --- What the request takes along. ---

    private val secrets = mapOf(
        "Authorization" to "Bearer secret",
        "Cookie" to "session=secret",
        "Proxy-Authorization" to "Basic secret",
        "Host" to "alias.test",
    )

    private fun getWithSecrets(address: String) {
        val request = Request.Builder().url(address).header("Accept", "text/html").apply { secrets.forEach { (name, value) -> header(name, value) } }
        client().newCall(request.build()).execute().use { assertEquals(200, it.code) }
    }

    /** What the solver itself sent to [new] carries nothing the plugin had set for another site, nor its pass. */
    private fun assertNoSecretsIn(repeated: Received, new: Site) {
        assertNull(repeated.headers.getFirst("Authorization"))
        assertNull(repeated.headers.getFirst("Proxy-Authorization"))
        assertEquals("cf_clearance=new-ok", repeated.cookie)
        assertEquals(new.address.removePrefix("http://"), repeated.headers.getFirst("Host"))
        assertEquals("text/html", repeated.headers.getFirst("Accept"), "the rest is kept")
        assertTrue(new.received.none { "old-ok" in it.cookie }, "the old site's pass never reaches the new one")
    }

    @Test
    fun `the plugin's credentials for the old site are not sent to the new one again`() {
        val new = Site("new.test", "new-ok")
        val old = Site("old.test", "old-ok") { path -> new.address + path }
        App(mapOf("old.test" to listOf(fresh("old-ok")), "new.test" to listOf(fresh("new-ok"))))
        getWithSecrets("${old.address}/title")
        assertNoSecretsIn(new.received.last(), new)
        val accepted = old.received.last()
        assertEquals("session=secret; cf_clearance=old-ok", accepted.cookie, "their own site still gets them")
        assertEquals("Bearer secret", accepted.headers.getFirst("Authorization"))
        assertTrue(old.received.none { "new-ok" in it.cookie })
    }

    @Test
    fun `nor when the old site has no check of its own`() {
        val new = Site("new.test", "new-ok")
        val old = Site("old.test", pass = null) { path -> new.address + path }
        val app = App(mapOf("new.test" to listOf(fresh("new-ok"))))
        getWithSecrets("${old.address}/title")
        assertEquals(listOf("new.test"), app.askedHosts)
        assertNoSecretsIn(new.received.last(), new)
    }

    @Test
    fun `a POST the old site sends on as it is reaches the new one with its body, the viewer's window only with a GET`() {
        val new = Site("new.test", "new-ok")
        val old = Site("old.test", "old-ok", status = 307) { path -> new.address + path }
        val app = App(mapOf("old.test" to listOf(fresh("old-ok")), "new.test" to listOf(fresh("new-ok"))))
        val post = Request.Builder().url("${old.address}/search").post("q=hello".toRequestBody()).build()
        assertEquals("new.test has /search", client().newCall(post).execute().use { it.body.string() })
        assertEquals(listOf("POST q=hello", "POST q=hello"), new.received.map { "${it.method} ${it.body}" })
        val question = app.asked.last().second.lines()
        assertTrue("method=GET" in question && "url=${new.address}/" in question, "$question")
        assertOldPassIsLeftAlone(app, old)
        assertNothingIsHeld()
    }

    @Test
    fun `a POST the old site turns into a GET stays one`() {
        val new = Site("new.test", "new-ok")
        val old = Site("old.test", "old-ok", status = 302) { new.address + "/results" }
        val app = App(mapOf("old.test" to listOf(fresh("old-ok")), "new.test" to listOf(fresh("new-ok"))))
        val post = Request.Builder().url("${old.address}/search").post("q=hello".toRequestBody()).build()
        assertEquals("new.test has /results", client().newCall(post).execute().use { it.body.string() })
        assertEquals(listOf("GET ", "GET "), new.received.map { "${it.method} ${it.body}" })
        assertOldPassIsLeftAlone(app, old)
    }

    // --- A request that ends early, and its time limit. ---

    @Test
    fun `a request cancelled while the new site is asked for withdraws that check and leaves the old pass alone`() {
        val new = Site("new.test", "new-ok")
        val old = Site("old.test", "old-ok") { path -> new.address + path }
        val app = App(mapOf("old.test" to listOf(fresh("old-ok")), "new.test" to listOf(fresh("new-ok"))), delayMs = 700)
        val call = client().newCall(Request.Builder().url("${old.address}/title").build())
        val failure = AtomicReference<Throwable?>()
        val caller = thread { failure.set(runCatching { call.execute().close() }.exceptionOrNull()) }
        val until = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (app.asked.size < 2 && System.nanoTime() < until) Thread.sleep(5)
        assertEquals("new.test", app.askedHosts.last())
        call.cancel()
        caller.join(500)
        assertFalse(caller.isAlive, "it stops waiting at once")
        assertTrue(failure.get() is IOException, "${failure.get()}")
        assertTrue(exchange.listFiles().orEmpty().none { it.name.startsWith("request-") }, "the check is withdrawn")
        app.stop()
        assertOldPassIsLeftAlone(app, old)
        assertNothingIsHeld()
    }

    @Test
    fun `the request's own time limit stands still for both checks`() {
        val new = Site("new.test", "new-ok")
        val old = Site("old.test", "old-ok") { path -> new.address + path }
        val app = App(mapOf("old.test" to listOf(fresh("old-ok")), "new.test" to listOf(fresh("new-ok"))), delayMs = 900)
        assertEquals("new.test has /title", client(limitMs = 700).get("${old.address}/title"))
        assertEquals(listOf("old.test", "new.test"), app.askedHosts)
    }

    // --- The log. ---

    @Test
    fun `the log names the site that answered, and nothing but hosts`() {
        val new = Site("new.test", "new-ok")
        val old = Site("old.test", "old-ok") { path -> new.address + path }
        App(mapOf("old.test" to listOf(fresh("old-ok")), "new.test" to listOf(fresh("new-ok"))))
        val log = logOf { client().get("${old.address}/title") }
        val told = log.filterNot { "asked the app" in it || "the app verified" in it }
        assertEquals(
            listOf(
                "[cloudflare] INFO challenge from old.test: status 403, server=cloudflare, cf-mitigated=challenge for GET",
                "[cloudflare] INFO retried request to old.test with the verification cookies: sent on to new.test, " +
                    "which answered status 403, server=cloudflare, cf-mitigated=challenge; old.test accepted them",
                "[cloudflare] INFO challenge from new.test: status 403, server=cloudflare, cf-mitigated=challenge for GET",
                "[cloudflare] INFO retried request to new.test with the verification cookies: status 200, server=cloudflare, " +
                    "cf-mitigated=null; the site accepted them",
            ),
            told,
        )
        assertTrue(log.none { "/title" in it || "-ok" in it }, "no address and no cookie value: $log")
    }

    // --- Races. ---

    @Test
    fun `many requests to the old site at once ask for each site once and leave the old pass alone`() {
        repeat(8) { round ->
            CloudflareSolver.reset()
            val new = Site("new.test", "new-ok")
            val old = Site("old.test", "old-ok") { path -> new.address + path }
            val app = App(mapOf("old.test" to listOf(saved("r1-1", "old-ok")), "new.test" to listOf(fresh("new-ok"))))
            val client = client()
            val answers = CopyOnWriteArrayList<String>()
            val start = CountDownLatch(1)
            val workers = (1..16).map { n ->
                thread(isDaemon = true) {
                    start.await()
                    answers.add(runCatching { client.get("${old.address}/p$n") }.getOrElse { "$it" })
                }
            }
            start.countDown()
            workers.forEach { it.join(20_000) }
            app.stop()
            assertEquals((1..16).map { "new.test has /p$it" }.toSet(), answers.toSet(), "round $round")
            assertEquals(listOf("old.test", "new.test"), app.askedHosts, "round $round")
            assertOldPassIsLeftAlone(app, old)
            assertNothingIsHeld()
        }
    }

    /**
     * The exact order: the first request's retry is on its way to the new site, without a pass; a second request has
     * the new site verified; only then does the first one's challenge arrive. It carried no pass, so it refuses none.
     */
    @Test
    fun `a challenge that arrives after another request had the new site verified uses that pass`() {
        val underWay = CountDownLatch(1)
        val verified = CountDownLatch(1)
        val new = Site("new.test", "new-ok", beforeAnswer = { request ->
            if (request.path == "/first" && "new-ok" !in request.cookie) {
                underWay.countDown()
                verified.await(10, TimeUnit.SECONDS)
            }
        })
        val old = Site("old.test", "old-ok") { path -> new.address + path }
        val app = App(mapOf("old.test" to listOf(fresh("old-ok")), "new.test" to listOf(fresh("new-ok"), fresh("another"))))
        val client = client()
        val first = AtomicReference<String>()
        val caller = thread { first.set(runCatching { client.get("${old.address}/first") }.getOrElse { "$it" }) }
        assertTrue(underWay.await(10, TimeUnit.SECONDS))
        assertEquals("new.test has /second", client.get("${old.address}/second"))
        verified.countDown()
        caller.join(10_000)
        assertEquals("new.test has /first", first.get())
        assertEquals(listOf("old.test", "new.test"), app.askedHosts)
        assertEquals(mapOf("cf_clearance" to "new-ok"), livePass(new)?.cookies)
        assertOldPassIsLeftAlone(app, old)
        assertNothingIsHeld()
    }
}
