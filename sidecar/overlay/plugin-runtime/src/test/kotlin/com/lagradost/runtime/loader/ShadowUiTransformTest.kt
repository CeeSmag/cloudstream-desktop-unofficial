package com.lagradost.runtime.loader

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

/**
 * Cache acceptance in [ExtensionLoader] must track [ShadowUiTransform.VERSION], otherwise
 * MultiSource/FlixProxy keeps a pre-remap JVM jar and fails verify with RequiresPermissionException.
 */
class ShadowUiTransformTest {
    @Test
    fun transformerVersionIsNonEmptyAndBumpable() {
        assertTrue(ShadowUiTransform.VERSION.isNotBlank())
        // Current sandbox pass (raw sockets + Thread + guarded InetAddress/URLConnection + WebView/BottomSheet + Canvas/Dialog/Path/UiModeManager + Compose bridges and key events).
        assertEquals("11", ShadowUiTransform.VERSION)
    }
}
