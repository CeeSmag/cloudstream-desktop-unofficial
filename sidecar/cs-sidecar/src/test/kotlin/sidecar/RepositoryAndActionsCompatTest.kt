package sidecar

import android.app.Activity
import android.content.Context
import com.lagradost.cloudstream3.TvType
import com.lagradost.cloudstream3.actions.VideoClickAction
import com.lagradost.cloudstream3.actions.VideoClickActionHolder
import com.lagradost.cloudstream3.plugins.BasePlugin
import com.lagradost.cloudstream3.plugins.PLUGINS_KEY
import com.lagradost.cloudstream3.plugins.PluginData
import com.lagradost.cloudstream3.plugins.PluginManager
import com.lagradost.cloudstream3.plugins.PluginWrapper
import com.lagradost.cloudstream3.plugins.Repository
import com.lagradost.cloudstream3.plugins.RepositoryManager
import com.lagradost.cloudstream3.plugins.SitePlugin
import com.lagradost.cloudstream3.ui.result.LinkLoadingResult
import com.lagradost.cloudstream3.ui.result.ResultEpisode
import com.lagradost.cloudstream3.ui.settings.extensions.REPOSITORIES_KEY
import com.lagradost.cloudstream3.ui.settings.extensions.RepositoryData
import com.lagradost.cloudstream3.utils.AppUtils.parseJson
import com.lagradost.cloudstream3.utils.ExtractorLinkType
import com.lagradost.cloudstream3.utils.txt
import kotlinx.coroutines.runBlocking
import java.io.File
import java.nio.file.Files
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class RepositoryAndActionsCompatTest {
    @Test
    fun `RepositoryData, Repository, SitePlugin, and PluginWrapper match official JSON and constructors`() {
        assertEquals("REPOSITORIES_KEY", REPOSITORIES_KEY)
        assertEquals("PLUGINS_KEY", PLUGINS_KEY)

        val r2 = RepositoryData("ExampleRepo", "https://example.test/repo.json")
        assertNull(r2.iconUrl)
        assertNull(r2.description)

        val r3 = RepositoryData("https://example.test/icon.png", "ExampleRepo", "https://example.test/repo.json")
        assertEquals("https://example.test/icon.png", r3.iconUrl)
        assertNull(r3.description)

        val r4 = parseJson<RepositoryData>(
            """{"iconUrl":"https://example.test/i.png","name":"ExampleRepo","url":"https://example.test/repo.json","description":"Sample desc"}""",
        )
        assertEquals("Sample desc", r4.description)

        val sitePlugin = PluginData(
            internalName = "ExampleTube",
            url = "https://example.test/ExampleTube.cs3",
            isOnline = true,
            filePath = "/tmp/ExampleTube.cs3",
            version = 3,
        ).toSitePlugin()
        assertEquals("ExampleTube", sitePlugin.internalName)
        assertEquals(3, sitePlugin.version)

        val wrapper = PluginWrapper.getLocalPluginWrapper(sitePlugin)
        assertEquals("ExampleTube", wrapper.plugin.internalName)

        for (cls in listOf(
            RepositoryData::class.java,
            Repository::class.java,
            SitePlugin::class.java,
            PluginWrapper::class.java,
            RepositoryManager::class.java,
            PluginData::class.java,
            PluginManager::class.java,
            VideoClickAction::class.java,
            VideoClickActionHolder::class.java,
            ResultEpisode::class.java,
            LinkLoadingResult::class.java,
        )) {
            val field = cls.getField("\$stable")
            assertEquals(Int::class.javaPrimitiveType, field.type, "${cls.name} must expose public static int \$stable")
            assertTrue(field.getInt(null) >= 0, "${cls.name} \$stable must be non-negative")
        }
    }

    @Test
    fun `RepositoryManager and PluginManager enforce desktop security boundaries`() = runBlocking {
        val tempDir = Files.createTempDirectory("cs-pm-sec-").toFile()
        val sentinelFile = File(tempDir, "keep-me.txt").apply { writeText("important") }
        try {
            val ctx = Context()
            assertNull(
                RepositoryManager.downloadPluginToFile(
                    ctx,
                    "https://example.test/evil.cs3",
                    File(tempDir, "evil.cs3"),
                    null,
                ),
            )
            assertFalse(File(tempDir, "evil.cs3").exists(), "downloadPluginToFile must not write files")

            RepositoryManager.removeRepository(ctx, RepositoryData("ExampleRepo", "https://example.test/repo.json"))
            PluginManager.deleteRepositoryData(tempDir.absolutePath)
            assertTrue(sentinelFile.exists(), "deleteRepositoryData must never delete host files")

            assertFalse(
                PluginManager.downloadPlugin(
                    Activity(),
                    "https://example.test/evil.cs3",
                    null,
                    "EvilPlugin",
                    File(tempDir, "evil.cs3"),
                    true,
                ),
            )
            assertFalse(PluginManager.deletePlugin(sentinelFile))
            assertTrue(sentinelFile.exists(), "deletePlugin must never delete host files")

            val hash = RepositoryManager.sha256(sentinelFile)
            assertTrue(hash.startsWith("sha256-") && hash.length == 7 + 64, "got $hash")

            assertEquals("https://example.test/repo.json", RepositoryManager.parseRepoUrl("cloudstreamrepo://example.test/repo.json"))
            assertEquals("https://example.test/repo.json", RepositoryManager.parseRepoUrl("https://cs.repo/?example.test/repo.json"))
        } finally {
            tempDir.deleteRecursively()
        }
    }

    @Test
    fun `VideoClickAction supports official subclass contract, zero-arg init, and safe no-op launch`() = runBlocking {
        val defaultAction = VideoClickAction()
        assertEquals("", defaultAction.name.toString())
        assertTrue(defaultAction.sourceTypes.contains(ExtractorLinkType.VIDEO))
        defaultAction.launch(null, null)
        defaultAction.launchResult(null, null)

        val custom = object : VideoClickAction() {
            override val name = txt("Sample Player")
            override val isPlayer = true
            override fun shouldShow(context: Context?, video: ResultEpisode?): Boolean = true
            override suspend fun runAction(
                context: Context?,
                video: ResultEpisode,
                result: LinkLoadingResult,
                index: Int?,
            ) {
                launch(null, null)
            }
        }
        custom.sourcePlugin = "/plugins/ExampleTube.cs3"
        val ep = ResultEpisode(
            headerName = "Sample Show",
            name = "Episode 1",
            poster = null,
            episode = 1,
            seasonIndex = 1,
            season = 1,
            data = "ep1",
            apiName = "ExampleTube",
            id = 1,
            index = 0,
            position = 500L,
            duration = 1000L,
            score = null,
            description = null,
            isFiller = false,
            tvType = TvType.TvSeries,
            parentId = 10,
        )
        VideoClickActionHolder.allVideoClickActions.add(custom)
        try {
            assertNotNull(VideoClickActionHolder.getByUniqueId(custom.uniqueId()))
            val options = VideoClickActionHolder.makeOptionMap(null, ep)
            assertTrue(options.any { it.first.toString() == "Sample Player" })
            assertTrue(VideoClickActionHolder.getPlayers().any { it.uniqueId() == custom.uniqueId() })
        } finally {
            VideoClickActionHolder.allVideoClickActions.remove(custom)
        }
    }

    @Test
    fun `race concurrent VideoClickAction registration and PluginManager unload across 8 threads`() {
        val threads = 8
        val iterations = 40
        val start = CountDownLatch(1)
        val done = CountDownLatch(threads)
        val failure = AtomicReference<Throwable?>(null)

        for (t in 0 until threads) {
            thread(isDaemon = true) {
                try {
                    start.await(5, TimeUnit.SECONDS)
                    for (i in 0 until iterations) {
                        val path = "/virtual/race_${t}_$i.cs3"
                        val plugin = object : BasePlugin() {}
                        plugin.filename = path
                        PluginManager.plugins[path] = plugin
                        PluginManager.urlPlugins["https://example.test/$t/$i"] = plugin

                        val action = object : VideoClickAction() {
                            override val name = txt("Action_${t}_$i")
                            override fun shouldShow(context: Context?, video: ResultEpisode?) = true
                        }.apply { sourcePlugin = path }
                        VideoClickActionHolder.allVideoClickActions.add(action)

                        VideoClickActionHolder.getPlayers()
                        PluginManager.unloadPlugin(path)

                        if (PluginManager.plugins.containsKey(path)) {
                            throw AssertionError("expected $path to be removed on unload")
                        }
                    }
                } catch (error: Throwable) {
                    failure.compareAndSet(null, error)
                } finally {
                    done.countDown()
                }
            }
        }

        start.countDown()
        assertTrue(done.await(20, TimeUnit.SECONDS))
        assertNull(failure.get(), "concurrent register/unload failed: ${failure.get()}")
    }
}
