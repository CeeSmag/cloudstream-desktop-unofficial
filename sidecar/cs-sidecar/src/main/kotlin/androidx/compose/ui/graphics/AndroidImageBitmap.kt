@file:JvmName("AndroidImageBitmap_androidKt")

package androidx.compose.ui.graphics

import android.graphics.Bitmap
import sidecar.settingsui.SkiaBitmaps

// Android's build of Compose has these two for its own bitmaps.

/** The picture for Compose; unlike on Android it does not follow later changes of the bitmap. */
fun Bitmap.asImageBitmap(): ImageBitmap = SkiaBitmaps.copyOf(this).toComposeImageBitmap()

fun ImageBitmap.asAndroidBitmap(): Bitmap {
    val pixels = IntArray(width * height)
    readPixels(pixels)
    return Bitmap.createBitmap(pixels, width, height, Bitmap.Config.ARGB_8888)
}
