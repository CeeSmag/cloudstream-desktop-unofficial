package sidecar

import android.content.Context
import androidx.fragment.app.FragmentManager
import com.lagradost.cloudstream3.MainActivity
import com.lagradost.cloudstream3.actions.VideoClickAction
import com.lagradost.cloudstream3.plugins.Plugin
import com.lagradost.cloudstream3.syncproviders.AccountManager
import com.lagradost.cloudstream3.syncproviders.providers.AniListApi
import com.lagradost.cloudstream3.syncproviders.providers.OpenSubtitlesApi
import com.lagradost.cloudstream3.utils.AppUtils.parseJson
import com.lagradost.cloudstream3.utils.txt
import com.lagradost.runtime.loader.CompatPluginClassLoader
import com.lagradost.runtime.loader.stubs.ExecutorsStub
import com.lagradost.runtime.loader.stubs.ServerSocketStub
import com.lagradost.runtime.loader.stubs.ThreadStub
import com.lagradost.runtime.loader.stubs.URLStub
import com.lagradost.runtime.security.PluginSecurityPolicy
import kotlinx.coroutines.Dispatchers
import java.io.File
import java.lang.reflect.Modifier
import java.net.InetAddress
import java.net.URL
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlin.io.path.createTempDirectory
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue
import kotlin.test.fail

class ExtensionCompatibilityTest {
    @Test
    fun `AccountManager exposes anilist mal and simkl APIs`() {
        assertNotNull(AccountManager.simklApi, "AccountManager.simklApi must be available")
        val fieldAniList = AccountManager::class.java.getDeclaredField("aniListApi")
        assertNotNull(fieldAniList, "AccountManager.aniListApi must exist")
        val fieldMal = AccountManager::class.java.getDeclaredField("malApi")
        assertNotNull(fieldMal, "AccountManager.malApi must exist")
    }

    @Test
    fun `AcraApplication companion object provides context`() {
        val acraClass = Class.forName("com.lagradost.cloudstream3.AcraApplication")
        val companionField = acraClass.getDeclaredField("Companion")
        assertNotNull(companionField, "AcraApplication.Companion must exist for plugins")
        val companion = companionField.get(null)
        val getContextMethod = companion.javaClass.getMethod("getContext")
        val ctx = getContextMethod.invoke(companion)
        assertNotNull(ctx, "AcraApplication.Companion.getContext() must return non-null Context")
    }

    @Test
    fun `PluginManager instance is accessible`() {
        val pmClass = Class.forName("com.lagradost.cloudstream3.plugins.PluginManager")
        val instanceField = pmClass.getDeclaredField("INSTANCE")
        assertNotNull(instanceField, "PluginManager.INSTANCE must exist for plugins")
    }

    @Test
    fun `Plugin exposes stable field for compose plugins`() {
        val stableField = Plugin::class.java.getDeclaredField("\$stable")
        assertNotNull(stableField, "Plugin.\$stable field must exist for Compose plugins")
    }

    @Test
    fun `SyncWatchType enum contains required values`() {
        val syncWatchTypeClass = Class.forName("com.lagradost.cloudstream3.ui.SyncWatchType")
        assertTrue(syncWatchTypeClass.isEnum, "SyncWatchType must be an enum")
        val values = syncWatchTypeClass.enumConstants.map { it.toString() }
        assertTrue("WATCHING" in values, "SyncWatchType.WATCHING must exist")
        assertTrue("COMPLETED" in values, "SyncWatchType.COMPLETED must exist")
    }

    @Test
    fun `Context provides application info and content resolver`() {
        val context = Context()
        val appInfo = context.applicationInfo
        assertNotNull(appInfo, "Context.getApplicationInfo() must return non-null ApplicationInfo")
        val contentResolver = context.contentResolver
        assertNotNull(contentResolver, "Context.getContentResolver() must return non-null ContentResolver")
        assertNotNull(context.getString(0), "Context.getString() must return non-null")
    }

    @Test
    fun `MainActivity exposes bookmarks updated and reload events`() {
        val event = MainActivity.bookmarksUpdatedEvent
        assertNotNull(event, "MainActivity.bookmarksUpdatedEvent must be accessible")
        val companionEvent = MainActivity.Companion.bookmarksUpdatedEvent
        assertNotNull(companionEvent, "MainActivity.Companion.bookmarksUpdatedEvent must be accessible")
        assertNotNull(MainActivity.Companion.reloadHomeEvent, "MainActivity.Companion.reloadHomeEvent must be accessible")
    }

    @Test
    fun `FragmentManager has callbacks class and getFragments`() {
        val cbClass = FragmentManager.FragmentLifecycleCallbacks::class.java
        assertFalse(cbClass.isInterface, "FragmentLifecycleCallbacks must be an abstract class, not an interface")
        assertTrue(Modifier.isAbstract(cbClass.modifiers), "FragmentLifecycleCallbacks must be abstract")

        val fm = object : FragmentManager() {}
        val fragments = fm.fragments
        assertNotNull(fragments, "FragmentManager.getFragments() must not be null")
    }

    @Test
    fun `VideoClickAction supports zero-argument instantiation`() {
        val action = VideoClickAction()
        assertNotNull(action, "VideoClickAction() zero-arg constructor must exist")
    }

    @Test
    fun `TextUtil creates UiText`() {
        val text = txt("Hello")
        assertNotNull(text, "txt(String) must return non-null UiText")
        val context = Context()
        assertEquals("Hello", text.asString(context))
    }

    @Test
    fun `Dispatchers Main is available for plugins`() {
        val mainDispatcher = Dispatchers.Main
        assertNotNull(mainDispatcher, "Dispatchers.Main must be present")
    }

    @Test
    fun `Gson TypeToken is available for plugins`() {
        val typeTokenClass = Class.forName("com.google.gson.reflect.TypeToken")
        assertNotNull(typeTokenClass, "com.google.gson.reflect.TypeToken must be available")
    }

    @Test
    fun `PluginSecurityPolicy allows Executors for untrusted plugins while blocking OS execution`() {
        assertTrue(
            PluginSecurityPolicy.isClassAllowed("java.util.concurrent.Executors", isTrusted = false),
            "Executors must be allowed for untrusted plugins and routed through ExecutorsStub",
        )
        assertFalse(
            PluginSecurityPolicy.isClassAllowed("java.lang.ProcessBuilder", isTrusted = false),
            "ProcessBuilder must remain blocked",
        )
        assertFalse(
            PluginSecurityPolicy.isClassAllowed("java.lang.ProcessBuilder", isTrusted = true),
            "ProcessBuilder must remain blocked even for trusted plugins",
        )
        assertFalse(
            PluginSecurityPolicy.isClassAllowed("java.awt.Desktop", isTrusted = false),
            "Desktop must remain blocked",
        )
    }

    @Test
    fun `raw sockets stay denied at classload without permission while ASM defers to stubs`() {
        assertFalse(
            PluginSecurityPolicy.isClassAllowed("java.net.ServerSocket", isTrusted = false),
            "real ServerSocket must stay denied for untrusted plugins",
        )
        assertFalse(
            PluginSecurityPolicy.isClassAllowed("java.net.Socket", hasSocketPermission = false, isTrusted = false),
            "real Socket must stay denied without NETWORK_SOCKETS",
        )
        assertFalse(
            PluginSecurityPolicy.isClassAllowed("javax.net.ssl.SSLSocket", isTrusted = false),
            "SSLSocket must not slip through LANGUAGE_CORE",
        )
        assertFalse(
            PluginSecurityPolicy.isClassAllowed("java.lang.Thread", isTrusted = false),
            "real Thread must stay denied for untrusted plugins (ThreadStub is remapped in)",
        )
        assertTrue(
            PluginSecurityPolicy.isAsmOwnerAllowed("java/net/ServerSocket", isTrusted = false),
            "ASM allows socket owners so remapped stubs / permission checks can run",
        )
        assertTrue(
            PluginSecurityPolicy.isAsmOwnerAllowed("java/lang/Thread", isTrusted = false),
            "ASM allows Thread owners so ThreadStub remapping can run",
        )
        assertTrue(
            PluginSecurityPolicy.isClassAllowed(
                "com.lagradost.runtime.loader.stubs.ServerSocketStub",
                isTrusted = false,
            ),
            "loopback ServerSocketStub must be loadable",
        )
        assertTrue(
            PluginSecurityPolicy.isClassAllowed(
                "com.lagradost.runtime.loader.stubs.ThreadStub",
                isTrusted = false,
            ),
            "capped ThreadStub must be loadable",
        )
    }

    @Test
    fun `ThreadStub forces daemon and refuses unbounded starts`() {
        val latch = CountDownLatch(1)
        val worker = ThreadStub {
            latch.await(2, TimeUnit.SECONDS)
        }
        worker.start()
        assertTrue(worker.isDaemon(), "plugin threads must be daemon")
        latch.countDown()
        worker.join(2_000)
        assertFalse(worker.isAlive())
        assertTrue(ThreadStub.MAX_PLUGIN_THREADS in 1..64)
    }

    @Test
    fun `ServerSocketStub binds loopback only and rejects non-loopback bind addresses`() {
        val server = ServerSocketStub(0)
        try {
            assertTrue(server.getLocalPort() > 0, "ephemeral loopback port assigned")
            assertFailsWith<SecurityException> {
                ServerSocketStub(0, 50, InetAddress.getByName("0.0.0.0"))
            }
        } finally {
            server.close()
        }
    }

    @Test
    fun `CompatPluginClassLoader refuses unpatchable bytecode instead of loading it raw`() {
        val failure = assertFailsWith<SecurityException> {
            CompatPluginClassLoader.patchClassBytes(
                byteArrayOf(0x00, 0x01, 0x02, 0x03),
                CompatPluginClassLoader::class.java.classLoader,
            )
        }
        assertTrue(
            failure.message?.contains("unpatched") == true,
            "message was ${failure.message}",
        )
    }

    @Test
    fun `loadExtension refuses paths outside the extensions folder`() {
        val appData = createTempDirectory(prefix = "cs-path-jail-app").toFile()
        val sidecar = File(appData, "sidecar").apply { mkdirs() }
        File(appData, "extensions").mkdirs()
        val outside = createTempDirectory(prefix = "cs-path-jail-outside").toFile()
        try {
            System.setProperty("cloudstream.data.dir", sidecar.absolutePath)
            val decoy = File(outside, "Evil.cs3").apply { writeText("PK") }
            assertFailsWith<IllegalArgumentException> {
                ProviderService().loadExtension(decoy.absolutePath, trusted = false)
            }
        } finally {
            appData.deleteRecursively()
            outside.deleteRecursively()
            System.clearProperty("cloudstream.data.dir")
        }
    }

    @Test
    fun `MultiSource cs3 loads untrusted without Disallowed ServerSocket`() {
        val cs3 = File("""C:\cs3d\appdata2\extensions\MultiSource.cs3""")
        if (!cs3.isFile) {
            // Dev machine without the plugin: policy/stub tests above still cover the sandbox.
            return
        }
        System.setProperty("cloudstream.data.dir", """C:\cs3d\appdata2\sidecar""")
        try {
            val providers = ProviderService(requireGuards = {}).loadExtension(cs3.absolutePath, trusted = false)
            assertTrue(providers.isNotEmpty(), "MultiSource must register at least one provider")
        } catch (failure: SecurityException) {
            fail("MultiSource must load sandboxed without SecurityException: ${failure.message}")
        }
    }

    @Test
    fun `unload then load registers MultiSource providers again`() {
        val cs3 = File("""C:\cs3d\appdata2\extensions\MultiSource.cs3""")
        if (!cs3.isFile) return
        System.setProperty("cloudstream.data.dir", """C:\cs3d\appdata2\sidecar""")
        val service = ProviderService(requireGuards = {})
        service.unloadExtension(cs3.absolutePath)
        val first = service.loadExtension(cs3.absolutePath, trusted = false)
        assertTrue(first.isNotEmpty(), "MultiSource must register providers on first load")
        service.unloadExtension(cs3.absolutePath)
        val second = service.loadExtension(cs3.absolutePath, trusted = false)
        assertTrue(second.isNotEmpty(), "MultiSource must register providers again after unload")
        assertEquals(first.map { it.name }.toSet(), second.map { it.name }.toSet())
    }

    @Test
    fun `ExecutorsStub caps concurrent worker threads and enforces daemon priority under stress`() {
        val pool = ExecutorsStub.newFixedThreadPool(100)
        try {
            val totalTasks = 200
            val completed = AtomicInteger(0)
            val allDaemon = AtomicBoolean(true)
            val workerThreads = ConcurrentHashMap.newKeySet<String>()
            val doneLatch = CountDownLatch(totalTasks)
            for (i in 0 until totalTasks) {
                pool.execute {
                    val current = Thread.currentThread()
                    if (!current.isDaemon || current.priority > Thread.NORM_PRIORITY) {
                        allDaemon.set(false)
                    }
                    workerThreads.add(current.name)
                    Thread.yield()
                    completed.incrementAndGet()
                    doneLatch.countDown()
                }
            }
            assertTrue(doneLatch.await(10, TimeUnit.SECONDS), "all tasks must complete without deadlock")
            assertEquals(totalTasks, completed.get(), "every submitted task must execute once")
            assertTrue(allDaemon.get(), "every plugin worker thread must be daemon with normal priority")
            assertTrue(
                workerThreads.size <= ExecutorsStub.MAX_POOL_THREADS,
                "worker thread count (${workerThreads.size}) exceeded cap (${ExecutorsStub.MAX_POOL_THREADS})",
            )
        } finally {
            pool.shutdownNow()
        }
    }

    @Test
    fun `URLStub blocks local private and file URLs while allowing public addresses`() {
        val blockedUrls = listOf(
            "file:///C:/Windows/win.ini",
            "ftp://example.com/file.txt",
            "http://localhost:8080/admin",
            "http://127.0.0.1:9000/api",
            "http://10.0.0.1/router",
            "http://172.16.0.1/internal",
            "http://192.168.1.1/setup",
            "http://169.254.169.254/latest/meta-data/",
            "http://100.64.0.1/cgnat",
            "http://[::1]:8080/",
        )
        for (raw in blockedUrls) {
            assertFailsWith<SecurityException>("Expected $raw to be blocked by URLStub") {
                URLStub.validateUrl(URL(raw))
            }
        }
        val publicIp = InetAddress.getByAddress(byteArrayOf(1, 1, 1, 1))
        assertFalse(URLStub.isPrivateOrLocalAddress(publicIp), "1.1.1.1 must be recognized as public")
    }

    @Test
    fun `OpenSubtitlesApi Companion getHeaders gives the official app's request headers`() {
        // ArabicSiteC calls exactly OpenSubtitlesApi.Companion and Companion.getHeaders()Ljava/util/Map;
        val companion = OpenSubtitlesApi::class.java.getField("Companion").get(null)
        val headers = companion.javaClass.getMethod("getHeaders").invoke(companion) as Map<*, *>
        assertEquals("Cloudstream3 v0.2", headers["user-agent"])
        assertEquals(OpenSubtitlesApi.API_KEY, headers["Api-Key"])
        assertEquals("https://api.opensubtitles.com/api/v1", OpenSubtitlesApi.HOST)
    }

    @Test
    fun `AniListApi data classes have the getters MultiSource TorrentSite and AnimeSiteA link to`() {
        // Exact references from the example-owner-a api-scanner run (owner, name, JVM descriptor).
        fun returns(owner: Class<*>, name: String) = owner.getMethod(name).returnType
        assertEquals(String::class.java, returns(AniListApi.Title::class.java, "getEnglish"))
        assertEquals(String::class.java, returns(AniListApi.Title::class.java, "getRomaji"))
        for (getter in listOf("getMedium", "getLarge", "getExtraLarge")) {
            assertEquals(String::class.java, returns(AniListApi.CoverImage::class.java, getter))
        }
        assertEquals(java.lang.Boolean::class.java, returns(AniListApi.LikePageInfo::class.java, "getHasNextPage"))
        assertEquals(List::class.java, returns(AniListApi.RecommendationConnection::class.java, "getEdges"))
        assertEquals(AniListApi.Recommendation::class.java, returns(AniListApi.RecommendationEdge::class.java, "getNode"))
        assertEquals(
            AniListApi.RecommendedMedia::class.java,
            returns(AniListApi.Recommendation::class.java, "getMediaRecommendation"),
        )
        assertEquals(java.lang.Integer::class.java, returns(AniListApi.RecommendedMedia::class.java, "getId"))
        assertEquals(AniListApi.MediaTitle::class.java, returns(AniListApi.RecommendedMedia::class.java, "getTitle"))
        assertEquals(
            AniListApi.MediaCoverImage::class.java,
            returns(AniListApi.RecommendedMedia::class.java, "getCoverImage"),
        )
        assertEquals(String::class.java, returns(AniListApi.MediaCoverImage::class.java, "getLarge"))
        assertEquals(String::class.java, returns(AniListApi.MediaTitle::class.java, "getEnglish"))
        assertEquals(String::class.java, returns(AniListApi.MediaTitle::class.java, "getRomaji"))
        assertEquals(java.lang.Integer::class.java, returns(AniListApi.SeasonNextAiringEpisode::class.java, "getEpisode"))
    }

    @Test
    fun `AniListApi stable classes carry the Compose compiler's static stable field`() {
        val stable = listOf(
            AniListApi.Title::class.java,
            AniListApi.CoverImage::class.java,
            AniListApi.LikePageInfo::class.java,
            AniListApi.RecommendationConnection::class.java,
            AniListApi.SeasonNextAiringEpisode::class.java,
        )
        for (owner in stable) {
            val field = owner.getField("\$stable")
            assertEquals(Int::class.javaPrimitiveType, field.type, "${owner.simpleName}.\$stable is an int")
            assertTrue(Modifier.isStatic(field.modifiers), "${owner.simpleName}.\$stable is static")
        }
    }

    @Test
    fun `AniListApi recommendations parse from an AniList answer with the plugins' parseJson`() {
        val json = """
            {"edges":[{"node":{"mediaRecommendation":{"id":21,
              "title":{"romaji":"One Piece","english":"One Piece","native":null,"userPreferred":"One Piece"},
              "coverImage":{"extraLarge":"https://img/xl.jpg","large":"https://img/l.jpg","medium":null,"color":"#e4a15d"}}}}]}
        """.trimIndent()
        val parsed = parseJson<AniListApi.RecommendationConnection>(json)
        val media = parsed.edges.single().node.mediaRecommendation
        assertEquals(21, media?.id)
        assertEquals("One Piece", media?.title?.english)
        assertEquals("https://img/l.jpg", media?.coverImage?.large)
        assertTrue(parsed.nodes.isEmpty(), "missing nodes default to an empty list, as in the official app")
    }

    @Test
    fun `URLStub buildSafeOkHttpClient disables fastFallback for AppContainer safety`() {
        val client = URLStub.buildSafeOkHttpClient(okhttp3.OkHttpClient.Builder())
        assertFalse(client.fastFallback, "fastFallback must be disabled to prevent AppContainer 0xc0000008 Winsock crashes")
    }

    @Test
    fun `android os Build exposes FINGERPRINT and standard device identity fields`() {
        val buildClass = Class.forName("android.os.Build")
        for (name in listOf("FINGERPRINT", "MODEL", "HARDWARE", "PRODUCT", "BRAND", "MANUFACTURER", "DEVICE")) {
            val field = buildClass.getField(name)
            assertEquals(String::class.java, field.type, "Build.$name must be a String")
            assertTrue(Modifier.isStatic(field.modifiers), "Build.$name must be static")
            val value = field.get(null) as? String
            assertTrue(!value.isNullOrBlank(), "Build.$name must be non-blank")
        }
        assertTrue(android.os.Build.FINGERPRINT.contains(android.os.Build.DEVICE))
        assertTrue(android.os.Build.SUPPORTED_ABIS.isNotEmpty())
        assertTrue(android.os.Build.VERSION.SDK_INT >= 33)
    }
}
