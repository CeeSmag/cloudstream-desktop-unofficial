package sidecar

import com.lagradost.cloudstream3.APIHolder
import com.lagradost.cloudstream3.HomePageList
import com.lagradost.cloudstream3.HomePageResponse
import com.lagradost.cloudstream3.MainAPI
import com.lagradost.cloudstream3.MainPageRequest
import com.lagradost.cloudstream3.mainPageOf
import com.lagradost.cloudstream3.newHomePageResponse
import com.lagradost.cloudstream3.plugins.Plugin
import com.lagradost.runtime.loader.ExtensionLoader
import java.util.concurrent.atomic.AtomicInteger
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class ProviderServiceHomeFlagTest {
    @Test
    fun `search-only provider emits no mainPage entries and skips getMainPage`() {
        val calls = AtomicInteger(0)
        val searchOnly = object : MainAPI() {
            override var name = "ExampleSearchOnlyFlagTest"
            override var mainUrl = "https://search-only.test"
            override val hasMainPage = false

            override suspend fun getMainPage(page: Int, request: MainPageRequest): HomePageResponse? {
                calls.incrementAndGet()
                throw NotImplementedError("search-only provider has no homepage")
            }
        }
        val service = ProviderService()
        val info = service.describe(searchOnly)
        assertFalse(info.hasMainPage)
        assertTrue(info.mainPage.isEmpty(), "dummy MainAPI.mainPage entry should not leak when hasMainPage=false")

        APIHolder.allProviders.add(searchOnly)
        try {
            val response = service.mainPage(searchOnly.name, 1, MainPageEntry("", "", false))
            assertNull(response)
            assertEquals(0, calls.get(), "getMainPage must never be called when hasMainPage=false")
        } finally {
            APIHolder.allProviders.remove(searchOnly)
        }
    }

    @Test
    fun `homepage provider emits declared entries and delegates mainPage`() {
        val calls = AtomicInteger(0)
        val withHome = object : MainAPI() {
            override var name = "SampleCineFlagTest"
            override var mainUrl = "https://sample-cine.test"
            override val hasMainPage = true
            override val mainPage = mainPageOf(
                "popular" to "Popular",
                "latest" to "Latest",
            )

            override suspend fun getMainPage(page: Int, request: MainPageRequest): HomePageResponse {
                calls.incrementAndGet()
                return newHomePageResponse(HomePageList(request.name, emptyList()), hasNext = false)
            }
        }
        val service = ProviderService()
        val info = service.describe(withHome)
        assertTrue(info.hasMainPage)
        assertEquals(listOf("Popular", "Latest"), info.mainPage.map { it.name })

        APIHolder.allProviders.add(withHome)
        try {
            val response = service.mainPage(withHome.name, 1, info.mainPage.first())
            assertNotNull(response)
            assertEquals(1, calls.get())
            assertEquals("Popular", response.items.first().name)
        } finally {
            APIHolder.allProviders.remove(withHome)
        }
    }

    @Test
    fun `describe reports a provider that wants its rows one after the other`() {
        val sequential = object : MainAPI() {
            override var name = "SampleCineSequentialTest"
            override var sequentialMainPage = true
            override var sequentialMainPageDelay = 250L
        }
        val usual = object : MainAPI() {
            override var name = "SampleCineParallelTest"
        }
        val service = ProviderService()
        assertTrue(service.describe(sequential).sequentialMainPage)
        assertEquals(250L, service.describe(sequential).sequentialMainPageDelay)
        assertFalse(service.describe(usual).sequentialMainPage)
        assertEquals(0L, service.describe(usual).sequentialMainPageDelay)
    }

    @Test
    fun `describe reports hasSettings matching plugin openSettings`() {
        val withPath = "/plugins/SampleWithSettings.cs3"
        val withoutPath = "/plugins/SampleWithoutSettings.cs3"
        val pluginWith = object : Plugin() {}.apply {
            filename = withPath
            openSettings = { _ -> }
        }
        val pluginWithout = object : Plugin() {}.apply {
            filename = withoutPath
        }
        val apiWith = object : MainAPI() {
            override var name = "SampleWithSettings"
        }.apply { sourcePlugin = withPath }
        val apiWithout = object : MainAPI() {
            override var name = "SampleWithoutSettings"
        }.apply { sourcePlugin = withoutPath }

        ExtensionLoader.plugins[withPath] = pluginWith
        ExtensionLoader.plugins[withoutPath] = pluginWithout
        try {
            val service = ProviderService()
            assertTrue(service.describe(apiWith).hasSettings)
            assertFalse(service.describe(apiWithout).hasSettings)
        } finally {
            ExtensionLoader.plugins.remove(withPath)
            ExtensionLoader.plugins.remove(withoutPath)
        }
    }
}
