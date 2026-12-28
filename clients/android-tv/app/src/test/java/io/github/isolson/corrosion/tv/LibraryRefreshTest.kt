package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.ui.LibraryViewModel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import kotlinx.coroutines.withTimeout
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class LibraryRefreshTest {
    @Test fun refreshKeepsLetterAndStaleResultsWhilePagingRetriesAtTheSameOffset() = runBlocking {
        Dispatchers.setMain(Dispatchers.Unconfined)
        try {
            MockWebServer().use { server ->
                fun page(id: String) = json("""{"Items":[{"Id":"$id"}],"TotalRecordCount":2}""")
                server.start()
                server.enqueue(page("all"))
                server.enqueue(page("first"))
                server.enqueue(MockResponse().setResponseCode(500))
                server.enqueue(page("second"))
                server.enqueue(MockResponse().setResponseCode(500))
                server.enqueue(page("updated"))
                val api = CorrosionApi(server.base(), CLIENT, { null })
                val vm = LibraryViewModel({ api }, "Movie")
                suspend fun checkPage(offset: Int, vararg ids: String) {
                    val result = withTimeout(5_000) { vm.ui.first { !it.loading } }
                    val url = checkNotNull(server.takeRequest().requestUrl)
                    assertEquals(offset.toString(), url.queryParameter("StartIndex"))
                    if (result.letter != "All") assertEquals("H", url.queryParameter("NameStartsWith"))
                    assertEquals(ids.toList(), result.items.map { it.id })
                    assertFalse(result.refreshing)
                }
                checkPage(0, "all")
                vm.pick("H")
                checkPage(0, "first")
                vm.loadMore()
                checkPage(1, "first")
                assertTrue(vm.ui.value.failed)
                assertFalse(vm.ui.value.refreshFailed)
                vm.loadMore()
                checkPage(1, "first", "second")
                vm.refresh()
                checkPage(0, "first", "second")
                assertTrue(vm.ui.value.refreshFailed)
                vm.refresh()
                checkPage(0, "updated")
                assertEquals("H", vm.ui.value.letter)
            }
        } finally {
            Dispatchers.resetMain()
        }
    }
}
