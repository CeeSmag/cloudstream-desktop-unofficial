package sidecar

import com.sun.nio.file.ExtendedOpenOption
import java.io.File
import java.nio.channels.FileChannel
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.nio.file.StandardOpenOption

/**
 * Renames [ready] to [target], where nobody can open it for [heldMs]: Windows refuses a file like this while the
 * app's rename still has it open, only for so short a time that a test would seldom meet it. Other systems never do.
 */
fun putInPlaceHeld(ready: File, target: File, heldMs: Long) {
    if (!System.getProperty("os.name").startsWith("Windows")) return check(ready.renameTo(target))
    FileChannel.open(ready.toPath(), StandardOpenOption.READ, ExtendedOpenOption.NOSHARE_READ).use {
        Files.move(ready.toPath(), target.toPath(), StandardCopyOption.ATOMIC_MOVE)
        check(runCatching { target.readText() }.isFailure) { "the file is not held" }
        Thread.sleep(heldMs)
    }
}
