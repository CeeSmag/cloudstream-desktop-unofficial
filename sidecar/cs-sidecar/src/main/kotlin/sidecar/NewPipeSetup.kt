package sidecar

import com.lagradost.cloudstream3.DownloaderTestImpl
import org.schabi.newpipe.extractor.NewPipe

/**
 * Gives NewPipe its downloader, as the official app does at start (`CommonActivity.init`:
 * `NewPipe.init(DownloaderTestImpl.getInstance())`). The library's YouTube extractor reads every
 * page through NewPipe; without a downloader each YouTube address (title trailers, and plugin
 * links to YouTube) failed at once with "downloader is null".
 */
object NewPipeSetup {
    /** Safe to call again: NewPipe keeps the one downloader. */
    fun install() {
        NewPipe.init(DownloaderTestImpl.getInstance())
        SidecarLog.debug { "NewPipe downloader set up (YouTube extractor)" }
    }
}
