package com.lagradost.runtime.loader.stubs

import com.lagradost.cloudstream3.network.WebViewResolver
import com.lagradost.runtime.loader.stubs.CloudflareExchangeFormat.Ask
import com.lagradost.runtime.loader.stubs.CloudflareExchangeFormat.Source
import com.lagradost.runtime.loader.stubs.CloudflareSolverRequests.Origin
import com.lagradost.runtime.loader.stubs.CloudflareSolverRequests.answeredRequest
import com.lagradost.runtime.loader.stubs.CloudflareSolverRequests.originOf
import com.lagradost.runtime.loader.stubs.CloudflareSolverRequests.redirectRequest
import com.lagradost.runtime.loader.stubs.CloudflareSolverRequests.verificationTarget
import okhttp3.Call
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Interceptor
import okhttp3.Request
import okhttp3.Response
import okio.AsyncTimeout
import java.io.File
import java.io.IOException
import java.io.InterruptedIOException
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/**
 * Passes Cloudflare's "verify you are human" check for plugins, at the network layer.
 *
 * A request that comes back as a Cloudflare challenge is not given to the plugin. Instead the app is
 * asked, through small files in [exchangeDir], to open a browser window on the site; when the viewer
 * has passed the check there, the app writes the cookies and the browser's `User-Agent` back, and the
 * effective request is repeated with them.
 *
 * What is shared is decided by what owns it. A clearance, a "not verified" answer, the one check in
 * flight and the choice of the browser window all belong to an [Origin] (scheme, host, port), so a page's
 * dozens of requests to different paths of one site cost one verification. The request file still names the
 * exact challenged URL (the window opens on it), and a clearance is attached per outbound hop to its own
 * origin only ([clearanceScope]), so it never reaches a redirect destination.
 *
 * OkHttp follows redirects by itself, so the site that answers can be another one than the request was sent to,
 * also when the request is repeated with a pass (a site that moved sends everybody on from behind its check). A
 * challenge therefore counts for the site that sent it: the pass of the one before is left alone, and the check
 * goes on for the new one, at most [MAX_REDIRECTS] sites further.
 *
 * Some sites (AnimeSiteB among them) do not accept those cookies over this program's own HTTP client:
 * Cloudflare also looks at how the connection is made. For such a site the requests are made by the
 * browser window itself ([BrowserFetch]), which Cloudflare accepts, and the plugin gets the browser's answer.
 *
 * The plugin never sees the challenge, so no plugin has to know about any of this. When the check is not
 * passed the request fails at once with an [IOException] that says why, instead of leaving the plugin waiting.
 *
 * Every step is written to stderr as `[cloudflare] LEVEL message`; the app keeps those lines in the
 * main log and in `cloudflare-logs.txt`, so what happened to a request can be followed from the log.
 *
 * The app keeps passes from earlier checks and may answer at once with one (`source=saved`). The site can
 * refuse a saved pass (the viewer's IP or the browser changed, or the site raised its protection): that says
 * nothing about this connection, so the request asks again naming the pass (`rejected=`), the app retires it
 * and checks the site in the window. Only a fresh pass from the window that is refused means the site does
 * not accept this connection's cookies at all.
 *
 * File format: [CloudflareExchangeFormat].
 */
object CloudflareSolver {
    /**
     * What passed the check for one origin; [browserOnly] means there are no cookies, only the browser window.
     * [source] says whether the app answered from a saved pass ([passId] names it), [validUntil] when its
     * clearance ends (epoch ms; null when the app did not say).
     */
    data class Clearance(
        val cookies: Map<String, String>,
        val userAgent: String,
        val obtainedAt: Long,
        val browserOnly: Boolean = false,
        val source: Source = Source.BROWSER,
        val passId: String? = null,
        val validUntil: Long? = null,
        val headers: Map<String, String> = emptyMap(),
    ) {
        /** True once its clearance has ended: sending it would only be challenged again. */
        fun isExpired(now: Long): Boolean = validUntil != null && validUntil <= now
    }

    /** What one browser verification produced: an origin-wide clearance or a per-request redirect. */
    private sealed class Solved {
        data class Cleared(val clearance: Clearance) : Solved()
        data class Redirected(val status: Int, val location: HttpUrl) : Solved()
    }

    /** What came of sending a request: the final response, or what has to be done before there is one. */
    private sealed class RequestOutcome {
        data class Done(val response: Response) : RequestOutcome()

        /** The browser found that the site of [from] sends it on to another one. */
        data class Redirect(val from: Request, val redirect: Solved.Redirected) : RequestOutcome()

        /** The site of [request] wants a check: [page], closed, is what it sent to a request that began at [sentAt]. */
        data class Challenged(val request: Request, val page: Response, val sentAt: Long) : RequestOutcome()
    }

    /** The app's answer to a verification request. */
    private data class Answer(val solved: Solved?, val reason: String, val remember: Boolean)

    /** Folder shared with the app; null (the default) turns the whole feature off. */
    @Volatile
    var exchangeDir: File? = null

    /** How long the viewer gets to pass the check before the request is given up on. */
    @Volatile
    var solveTimeoutMs: Long = 4 * 60 * 1000L

    /** How long a host that was not verified is left alone, so a page's many requests do not ask again and again. */
    @Volatile
    var declineMemoryMs: Long = 5 * 60 * 1000L

    /** How often a waiting request says it is still waiting. */
    @Volatile
    var heartbeatMs: Long = 10_000L

    /** The clock that orders requests and answers; tests replace it to make a race exact. */
    @Volatile
    var clock: () -> Long = { System.currentTimeMillis() }

    /** How often the answer is looked for. Someone is waiting for it, so the look is frequent; it costs one file check. */
    private const val POLL_MS = 50L

    /** How many saved passes one request may find refused before it gives up (each is retired by the app). */
    private const val MAX_SAVED_REFUSALS = 3

    /** How many times one request may be sent on to another site during Cloudflare verification. */
    private const val MAX_REDIRECTS = 5

    private val clearances = ConcurrentHashMap<Origin, Clearance>()
    private val declined = ConcurrentHashMap<Origin, Declined>()
    private val challengeLocks = ConcurrentHashMap<Origin, Any>()

    /** Origins whose requests go through their verified browser document: the HTTP client alone is refused. */
    private val browserOnly = ConcurrentHashMap.newKeySet<Origin>()

    private data class Declined(val until: Long, val reason: String)

    /**
     * The last "ask again next time" answer per origin (the app only wants the viewer's go-ahead) and when
     * it came. Requests that queued for the origin while it was being asked share that answer, so one page
     * load with dozens of requests costs one round trip to the app, not one each.
     */
    private val retryAnswers = ConcurrentHashMap<Origin, Declined>()

    /**
     * A saved pass the site refused, per origin, until the next question to the app names it. Whichever
     * request asks next (they may share one fresh check) reports it, once, so the app retires that pass.
     */
    private val refusedSaved = ConcurrentHashMap<Origin, String>()

    /**
     * Makes dropping a refused saved pass and naming it in [refusedSaved] one step, and a check's look for a
     * live clearance happen before or after it, never between: a check started in between found neither the
     * pass nor its name, and asked the app again without naming the refused pass.
     */
    private val refusalLock = Any()

    /**
     * The interceptor to add to every HTTP client plugins use. On the shared clients it is the outermost of
     * the app's own, so it also turns a refusal from further in into a failed call ([URLStub.refusedAsFailure]).
     */
    val interceptor: Interceptor = Interceptor { chain -> URLStub.refusedAsFailure { intercept(chain) } }

    /**
     * Attaches an origin's clearance to the outbound request for that origin, on every hop. It is looked
     * up per hop, never carried on the request, so a redirect to another origin cannot receive it.
     */
    val clearanceScope: Interceptor = Interceptor { chain ->
        val request = chain.request()
        val known = liveClearance(originOf(request.url))
        chain.proceed(if (known != null && !known.browserOnly) withClearance(request, known) else request)
    }

    /** Live clearance for [url]'s exact origin, or null when missing or expired. */
    fun clearanceFor(url: HttpUrl): Clearance? = liveClearance(originOf(url))

    /** The origin's clearance, unless it has ended (then it is dropped, and the site will be asked again). */
    private fun liveClearance(origin: Origin): Clearance? {
        val known = clearances[origin] ?: return null
        if (!known.isExpired(clock())) return known
        if (clearances.remove(origin, known)) log("INFO", "the pass for ${origin.host} has ended; not sending it")
        return null
    }

    /** One log line the app picks up by its `[cloudflare]` tag. */
    fun log(level: String, message: String) = System.err.println("[cloudflare] $level $message")

    /*
     * Not private: PITest skips private methods called only from a static initializer (the FAQ's static
     * initializer filter), and this one is called only from the [interceptor] lambda created in this object's
     * initializer. Private, it and everything it calls (the whole solver) were never mutation-tested.
     */
    internal fun intercept(chain: Interceptor.Chain): Response {
        val dir = exchangeDir ?: return chain.proceed(chain.request())
        var outcome = send(chain, chain.request(), dir)
        var moves = 0
        // The sites that let this request in with their pass and sent it on to another site's check.
        val passedSites = mutableSetOf<Origin>()
        while (true) {
            outcome = when (val reached = outcome) {
                is RequestOutcome.Done -> return reached.response
                is RequestOutcome.Redirect -> send(chain, nextRedirect(reached.from, reached.redirect, ++moves), dir)
                is RequestOutcome.Challenged -> passCheck(chain, reached, dir, passedSites).also {
                    if (it is RequestOutcome.Challenged) {
                        refuseTooManyMoves(reached.request.url.host, ++moves)
                        passedSites += originOf(reached.request.url)
                    }
                }
            }
        }
    }

    /** Sends [request]: over this connection, or through the browser window when its site lets in nothing else. */
    private fun send(chain: Interceptor.Chain, request: Request, dir: File): RequestOutcome {
        if (originOf(request.url) in browserOnly) return viaBrowser(chain.call(), request, dir)
        val sentAt = clock()
        val response = chain.proceed(request)
        return if (isChallenge(response)) challengedBy(response, request, sentAt) else RequestOutcome.Done(response)
    }

    /** Closes the challenge [page] that came for [sent] and says whose check it is: that of the site that sent it. */
    private fun challengedBy(page: Response, sent: Request, sentAt: Long): RequestOutcome.Challenged {
        page.close()
        val request = answeredRequest(sent, page)
        log("INFO", "challenge from ${request.url.host}: ${describe(page)} for ${request.method}")
        return RequestOutcome.Challenged(request, page, sentAt)
    }

    /** Gets [challenge]'s request past the check of its site, asking the app if needed. */
    private fun passCheck(
        chain: Interceptor.Chain,
        challenge: RequestOutcome.Challenged,
        dir: File,
        passedSites: Set<Origin>,
    ): RequestOutcome {
        val request = challenge.request
        val origin = originOf(request.url)
        if (request.method != "GET" && request.body?.isOneShot() == true) {
            log("WARN", "cannot verify ${origin.host}: one-shot ${request.method} body cannot be replayed")
            throw IOException("Cloudflare verification of ${origin.host} was not completed: one-shot ${request.method} body cannot be replayed")
        }
        if (origin in browserOnly) return viaBrowser(chain.call(), request, dir)
        // A clearance obtained after this request began was not the one it carried, so it is not expired.
        val refused = clearances[origin]?.takeIf { it.obtainedAt < challenge.sentAt }
        // It took its pass, sent the request on, and refuses the pass now: asking the viewer again starts another round.
        if (refused?.source == Source.BROWSER && origin in passedSites) {
            return refusedFreshPass(chain.call(), request, dir, challenge.page)
        }
        refused?.let { dropRefused(origin, it) }
        return when (val solved = solve(chain.call(), request, challenge.sentAt)) {
            is Solved.Cleared -> retryWithClearance(chain, request, dir, solved.clearance)
            is Solved.Redirected -> RequestOutcome.Redirect(request, solved)
        }
    }

    /** Builds the next request for a verified cross-origin redirect, enforcing hop limits and stripping credentials. */
    private fun nextRedirect(from: Request, redirect: Solved.Redirected, count: Int): Request {
        val host = originOf(from.url).host
        refuseTooManyMoves(host, count)
        if (redirect.location == from.url) {
            log("WARN", "$host redirected back to the same URL during Cloudflare verification")
            throw IOException("Cloudflare verification of $host was not completed: redirect loop")
        }
        return redirectRequest(from, redirect.location, redirect.status)
    }

    /** Ends a request that [host] sends on to yet another site, for the [count]th time. */
    private fun refuseTooManyMoves(host: String, count: Int) {
        if (count <= MAX_REDIRECTS) return
        log("WARN", "$host redirected too many times during Cloudflare verification ($count)")
        throw IOException("Cloudflare verification of $host was not completed: too many redirects")
    }

    /** The site refused [clearance]: it is dropped, and if it was a saved pass the app hears which. */
    private fun dropRefused(origin: Origin, clearance: Clearance) {
        synchronized(refusalLock) {
            if (!clearances.remove(origin, clearance) || clearance.source != Source.SAVED) return
            refusedSaved[origin] = clearance.passId ?: CloudflareExchangeFormat.UNNAMED_PASS
        }
        log("WARN", "${origin.host} refused the saved pass ${clearance.passId}; the app will check it again")
    }

    /**
     * Repeats [request] with [first] (and, while the site refuses saved passes, with what the app answers
     * instead). A refused saved pass is named to the app, which retires it and checks the site again; the
     * re-check is asked with the time the refused request was sent, so requests refused at once share it.
     * A challenge from another site refuses nothing: it is that site's check, for the caller to go on with.
     */
    private fun retryWithClearance(chain: Interceptor.Chain, request: Request, dir: File, first: Clearance): RequestOutcome {
        val origin = originOf(request.url)
        var used = first
        var refusals = 0
        while (true) {
            if (used.browserOnly) return viaBrowserOnly(chain.call(), request, dir)
            val sentAt = clock()
            val retried = proceedLogged(chain, request, used)
            if (!isChallenge(retried) || originOf(retried.request.url) != origin) {
                logAccepted(origin, retried)
                return if (isChallenge(retried)) challengedBy(retried, request, sentAt) else RequestOutcome.Done(retried)
            }
            retried.close()
            if (used.source != Source.SAVED) return refusedFreshPass(chain.call(), request, dir, retried)
            dropRefused(origin, used)
            if (++refusals > MAX_SAVED_REFUSALS) break
            when (val next = solve(chain.call(), request, sentAt)) {
                is Solved.Cleared -> used = next.clearance
                is Solved.Redirected -> return RequestOutcome.Redirect(request, next)
            }
        }
        log("ERROR", "${origin.host} refused $refusals saved passes in a row; giving up on this request")
        throw IOException("Cloudflare verification of ${origin.host} was not completed: the site refused every saved pass")
    }

    /**
     * Sends the retried request. If it fails (cancelled, timed out, a TLS or DNS error), the failure is the
     * plugin's to handle, but it is logged here first: otherwise the Cloudflare log ends at "verified" and
     * only the plugin's own stack trace says what became of the request.
     */
    private fun proceedLogged(chain: Interceptor.Chain, request: Request, used: Clearance): Response =
        try {
            chain.proceed(request)
        } catch (failure: IOException) {
            val from = if (used.source == Source.SAVED) "saved pass ${used.passId}" else "fresh pass"
            val host = originOf(request.url).host
            // A cancelled call is the plugin (or the app) no longer wanting the answer, not a problem with the pass.
            if (chain.call().isCanceled()) log("INFO", "retry to $host with the $from stopped: the request was cancelled")
            else log("WARN", "retry to $host with the $from failed: ${failure.javaClass.simpleName}: ${failure.message}")
            throw failure
        }

    /** The browser was not challenged: there are no cookies to send, so the origin is served by its window. */
    private fun viaBrowserOnly(call: Call, request: Request, dir: File): RequestOutcome {
        val origin = originOf(request.url)
        log("INFO", "${origin.host} does not challenge the browser, only this connection; its requests are made by the browser window")
        browserOnly.add(origin)
        return viaBrowser(call, request, dir)
    }

    /** [origin] let the request in with its pass; [answer] is its own, or that of a site it sent the request on to. */
    private fun logAccepted(origin: Origin, answer: Response) {
        val by = originOf(answer.request.url)
        val (sentOn, site) = if (by == origin) "" to "the site" else "sent on to ${by.host}, which answered " to origin.host
        log("INFO", "retried request to ${origin.host} with the verification cookies: $sentOn${describe(answer)}; $site accepted them")
    }

    /** The site of [request] challenged it again, with [page], in spite of a fresh pass: the cookies alone are not accepted. */
    private fun refusedFreshPass(call: Call, request: Request, dir: File, page: Response): RequestOutcome {
        val origin = originOf(request.url)
        clearances.remove(origin)
        log(
            "WARN",
            "${origin.host} did not accept the verification cookies over this connection (${describe(page)}); " +
                "from now on its requests are made by the browser window",
        )
        browserOnly.add(origin)
        return viaBrowser(call, request, dir)
    }

    /**
     * Makes [request] in the origin's browser window; verifies again once if the window is gone or its pass
     * has expired. If a fresh verification still leaves no way in, the origin is declined for a while.
     */
    private fun viaBrowser(call: Call, request: Request, dir: File): RequestOutcome {
        val origin = originOf(request.url)
        val first = try {
            BrowserFetch.fetch(request, dir)
        } catch (gone: BrowserUnavailable) {
            log("WARN", "the browser window for ${origin.host} is gone (${gone.message}); verifying again")
            null
        }
        if (first != null && !isChallenge(first)) return RequestOutcome.Done(first)
        first?.close()
        if (first != null) log("WARN", "the browser got a Cloudflare challenge again for ${origin.host}; verifying again")
        when (val solved = solve(call, request, clock(), Ask(needsBrowser = true))) {
            is Solved.Redirected -> {
                browserOnly.remove(origin)
                return RequestOutcome.Redirect(request, solved)
            }
            is Solved.Cleared -> Unit
        }
        val second = try {
            BrowserFetch.fetch(request, dir)
        } catch (gone: BrowserUnavailable) {
            throw unreachable(origin, "no browser window can make its requests (${gone.message})")
        }
        if (!isChallenge(second)) return RequestOutcome.Done(second)
        second.close()
        throw unreachable(origin, "Cloudflare still showed its check even in the browser window")
    }

    /** Neither the cookies nor the browser window get in: stop asking for a while and say so once. */
    private fun unreachable(origin: Origin, why: String): IOException {
        browserOnly.remove(origin)
        clearances.remove(origin)
        val reason = "$why; ${origin.host} cannot be reached"
        declined[origin] = Declined(System.currentTimeMillis() + declineMemoryMs, reason)
        log("ERROR", "$reason; not asking again for ${declineMemoryMs / 1000}s")
        return IOException("Cloudflare verification of ${origin.host} was not completed: $reason")
    }

    /** True when [response] is a Cloudflare challenge page (not a plain block, which no browser can pass). */
    fun isChallenge(response: Response): Boolean =
        response.header("cf-mitigated").equals("challenge", ignoreCase = true)

    private fun describe(response: Response) =
        "status ${response.code}, server=${response.header("server")}, cf-mitigated=${response.header("cf-mitigated")}"

    /** [request] with the cookies and browser identity that passed the check. */
    fun withClearance(request: Request, clearance: Clearance): Request {
        val sent = request.header("Cookie").orEmpty().split(";")
            .map(String::trim)
            .filterNot { "cf_clearance" in clearance.cookies && it.substringBefore("=").trim() == "cf_clearance" }
            .joinToString("; ")
        val already = sent.split(";").map { it.substringBefore("=").trim() }.toSet()
        val extra = clearance.cookies.filterKeys { it !in already }.map { "${it.key}=${it.value}" }
        val cookie = (listOf(sent).filter { it.isNotBlank() } + extra).joinToString("; ")
        val builder = request.newBuilder().header("User-Agent", clearance.userAgent)
        for ((name, value) in clearance.headers) {
            if (request.header(name) == null) {
                builder.header(name, value)
            }
        }
        return (if (cookie.isEmpty()) builder else builder.header("Cookie", cookie)).build()
    }

    /**
     * [solveNow] for a request of [call], with the call's own time limit paused while it waits.
     *
     * A plugin gives each request a time limit (OkHttp's call timeout; a common plugin helper uses 10 s) for its
     * network work. This solver sits on every client, so the plugin never asked for a Cloudflare check, and the
     * check may wait for the viewer: a check slower than the limit made OkHttp cancel the request just before
     * its retry, and that source was lost. So the limit stops while the check runs (or while this request
     * queues behind another request's check of the same origin) and starts again, whole, for the retry. Our
     * own bound on the wait stays ([solveTimeoutMs], or the viewer declining). A request already out of time is
     * not revived and costs no check; a cancelled request still fails, since cancelling does not use the limit,
     * and it stops waiting at once: its check is withdrawn, so the viewer is not left verifying a site for a
     * search that is gone.
     */
    private fun solve(call: Call, challenged: Request, sentAt: Long, ask: Ask = Ask()): Solved =
        outsideCallLimit(call) { solveNow(call, challenged, sentAt, ask) }

    /**
     * Runs [wait] with [call]'s time limit stopped, then starts the limit again in full. OkHttp keeps the limit
     * in an [AsyncTimeout] (its watchdog cancels the call when it fires); leaving it stops the watchdog and says
     * whether it had already fired. Any other [okio.Timeout] has no watchdog to stop, so [wait] just runs.
     */
    internal fun <T> outsideCallLimit(call: Call, wait: () -> T): T {
        val limit = call.timeout() as? AsyncTimeout ?: return wait()
        if (limit.exit()) throw InterruptedIOException("timeout")
        try {
            return wait()
        } finally {
            limit.enter()
        }
    }

    /**
     * The origin of [challenged] has been verified, asking the app if needed. Requests to one origin share
     * the one check in flight whatever their paths; [sentAt] is when the request began, so a clearance
     * obtained since then is used instead of asking again.
     */
    private fun solveNow(call: Call, challenged: Request, sentAt: Long, ask: Ask = Ask()): Solved {
        val origin = originOf(challenged.url)
        val host = origin.host
        refuseIfDeclined(origin)
        val waitingSince = clock()
        synchronized(challengeLocks.computeIfAbsent(origin) { Any() }) {
            synchronized(refusalLock) { liveClearance(origin) }?.takeIf { it.obtainedAt >= sentAt }?.let {
                log("INFO", "$host was verified while this request waited; using that")
                return Solved.Cleared(it)
            }
            refuseIfDeclined(origin)
            // Strictly later: a request that starts in the same millisecond as the answer came after it
            // (it did not queue for it), so it asks the app again.
            retryAnswers[origin]?.takeIf { it.until > waitingSince }?.let {
                log("INFO", "$host was asked about while this request waited (${it.reason}); failing at once")
                throw IOException("Cloudflare verification of $host was not completed: ${it.reason}")
            }
            refuseIfCancelled(call, host)
            val answer = askApp(call, origin, challenged, ask.copy(rejectedPass = ask.rejectedPass ?: refusedSaved.remove(origin)))
            return when (val solved = answer.solved) {
                is Solved.Cleared -> {
                    clearances[origin] = solved.clearance
                    WebViewResolver.webViewUserAgent = solved.clearance.userAgent
                    solved
                }
                is Solved.Redirected -> solved
                null -> {
                    if (!answer.remember) retryAnswers[origin] = Declined(clock(), answer.reason)
                    if (answer.remember) declined[origin] = Declined(System.currentTimeMillis() + declineMemoryMs, answer.reason)
                    log("WARN", "verification of $host not done: ${answer.reason}" + (if (answer.remember) "; not asking again for ${declineMemoryMs / 1000}s" else ""))
                    throw IOException("Cloudflare verification of $host was not completed: ${answer.reason}")
                }
            }
        }
    }

    /**
     * A cancelled request (its link search was stopped, the plugin gave up on it) needs no check: asking the
     * viewer for it would only show a prompt nobody is waiting for. Fails like OkHttp fails a cancelled call.
     */
    private fun refuseIfCancelled(call: Call, host: String) {
        if (!call.isCanceled()) return
        log("INFO", "the request to $host was cancelled; not waiting for its verification")
        throw IOException("Canceled")
    }

    private fun refuseIfDeclined(origin: Origin) {
        val earlier = declined[origin] ?: return
        if (System.currentTimeMillis() >= earlier.until) {
            declined.remove(origin, earlier)
            return
        }
        log("INFO", "${origin.host} was not verified a moment ago (${earlier.reason}); failing at once, not asking again yet")
        throw IOException("Cloudflare verification of ${origin.host} was not completed: ${earlier.reason}")
    }

    /** Writes the request file for the challenged origin and waits for the answer. */
    private fun askApp(call: Call, origin: Origin, challenged: Request, ask: Ask): Answer {
        val dir = exchangeDir ?: return Answer(null, "verification is off", false)
        val host = origin.host
        val (url, syntheticProbe) = verificationTarget(challenged)
        val id = UUID.randomUUID().toString()
        val request = File(dir, "request-$id.txt")
        val result = File(dir, "result-$id.txt")
        try {
            dir.mkdirs()
            val pending = File(dir, "request-$id.tmp")
            pending.writeText(CloudflareExchangeFormat.requestText(id, host, url.toString(), "GET", ask))
            if (!pending.renameTo(request)) throw IOException("could not publish Cloudflare verification request $id")
            log("INFO", "asked the app to verify $host (request $id, answer expected within ${solveTimeoutMs / 1000}s)")
            return waitForResult(call, result, host, challenged.method, syntheticProbe)
        } finally {
            request.delete()
            result.delete()
        }
    }

    /** Waits for the app's answer; a cancelled [call] stops it, and [askApp] then withdraws the request file. */
    private fun waitForResult(call: Call, result: File, host: String, method: String, syntheticProbe: Boolean): Answer {
        val startedAt = System.currentTimeMillis()
        val giveUpAt = startedAt + solveTimeoutMs
        var nextBeat = startedAt + heartbeatMs
        while (System.currentTimeMillis() < giveUpAt) {
            readAnswer(result)?.let { return interpret(it, host, System.currentTimeMillis() - startedAt, method, syntheticProbe) }
            refuseIfCancelled(call, host)
            if (System.currentTimeMillis() >= nextBeat) {
                log("INFO", "still waiting for the viewer to verify $host (${(System.currentTimeMillis() - startedAt) / 1000}s)")
                nextBeat += heartbeatMs
            }
            Thread.sleep(POLL_MS)
        }
        log("WARN", "no answer from the app for $host after ${solveTimeoutMs / 1000}s (is the app's verification watcher running?)")
        return Answer(null, "no answer within ${solveTimeoutMs / 1000}s", true)
    }

    /**
     * The text of a file the app puts into the exchange folder; null while there is none to read. Windows refuses a file
     * that is there for as long as the app's rename has it open, so whoever waits for one looks again at the next poll.
     */
    internal fun readAnswer(file: File): String? =
        if (file.isFile) try { file.readText() } catch (_: IOException) { null } else null

    private fun interpret(text: String, host: String, tookMs: Long, method: String, syntheticProbe: Boolean): Answer {
        val clearance = parseResult(text)
        if (clearance != null) {
            val from = if (clearance.source == Source.SAVED) "a saved pass (${clearance.passId})" else "the browser"
            log("INFO", "the app verified $host after ${tookMs / 1000}s from $from: cookies=${clearance.cookies.keys} userAgent=${clearance.userAgent}")
            return Answer(Solved.Cleared(clearance), "", false)
        }
        val redirect = CloudflareExchangeFormat.parseRedirect(text)
        if (redirect != null) {
            val target = redirect.location.toHttpUrlOrNull()
                ?.takeIf { (it.scheme == "http" || it.scheme == "https") && it.username.isEmpty() && it.password.isEmpty() }
                ?: return Answer(null, "the browser received an invalid redirect", true)
            if (syntheticProbe) {
                log("WARN", "$host redirected the GET verification probe (${redirect.status}) to ${target.host}; cannot safely redirect $method")
                return Answer(null, "the verification probe redirected to ${target.host}; cannot safely redirect $method", true)
            }
            log("INFO", "$host was not challenged in the browser and redirected (${redirect.status}) to ${target.host}; following the redirect")
            return Answer(Solved.Redirected(redirect.status, target), "", false)
        }
        return Answer(null, CloudflareExchangeFormat.reason(text), !CloudflareExchangeFormat.isRetry(text))
    }

    /** Reads what the app wrote (see [CloudflareExchangeFormat.parseClearance]), obtained now. */
    fun parseResult(text: String): Clearance? = CloudflareExchangeFormat.parseClearance(text, clock())

    /** Forgets everything learned; used by tests. */
    fun reset() {
        clearances.clear()
        challengeLocks.clear()
        declined.clear()
        retryAnswers.clear()
        refusedSaved.clear()
        browserOnly.clear()
        WebViewResolver.webViewUserAgent = null
        clock = { System.currentTimeMillis() }
    }
}
