package android.widget

import android.content.Context
import android.graphics.Rect
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.View.MeasureSpec
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import org.junit.jupiter.api.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** Where Android puts views: the rules plugins count on when they build their settings. */
class ViewLayoutTest {
    private val context = Context()

    private fun box(width: Int, height: Int) = View(context).apply {
        minimumWidth = width
        minimumHeight = height
    }

    private fun ViewGroup.show(width: Int, height: Int) = apply {
        measure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(height, MeasureSpec.EXACTLY))
        layout(0, 0, width, height)
    }

    private val View.place get() = Rect(left, top, right, bottom)

    private fun row(orientation: Int) = LinearLayout(context).also { it.orientation = orientation }

    @Test
    fun `weights share what the others leave`() {
        val row = row(LinearLayout.HORIZONTAL)
        val fixed = box(40, 10).also { row.addView(it, LinearLayout.LayoutParams(40, 10)) }
        val one = box(0, 10).also { row.addView(it, LinearLayout.LayoutParams(0, 10, 1f)) }
        val three = box(0, 10).also { row.addView(it, LinearLayout.LayoutParams(0, 10, 3f)) }
        row.show(240, 50)
        assertEquals(Rect(0, 0, 40, 10), fixed.place)
        assertEquals(Rect(40, 0, 90, 10), one.place)
        assertEquals(Rect(90, 0, 240, 10), three.place)
    }

    @Test
    fun `a column stacks its children with margins and leaves out those that are gone`() {
        val column = row(LinearLayout.VERTICAL).apply { setPadding(5, 6, 7, 8) }
        val first = box(30, 20).also { column.addView(it, LinearLayout.LayoutParams(MATCH_PARENT, 20)) }
        val gone = box(30, 20).also { column.addView(it) }
        gone.visibility = View.GONE
        val last = box(30, 20)
        column.addView(last, LinearLayout.LayoutParams(30, 20).apply { topMargin = 4; gravity = Gravity.END })
        column.show(100, 200)
        assertEquals(Rect(5, 6, 93, 26), first.place)
        assertEquals(Rect(63, 30, 93, 50), last.place)
    }

    @Test
    fun `a frame places by gravity and grows with its largest child`() {
        val frame = FrameLayout(context)
        val middle = box(20, 10).also { frame.addView(it, FrameLayout.LayoutParams(20, 10, Gravity.CENTER)) }
        val corner = box(20, 10)
        frame.addView(corner, FrameLayout.LayoutParams(20, 10, Gravity.BOTTOM or Gravity.END))
        frame.show(100, 60)
        assertEquals(Rect(40, 25, 60, 35), middle.place)
        assertEquals(Rect(80, 50, 100, 60), corner.place)
        frame.measure(MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED), MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED))
        assertEquals(20 to 10, frame.measuredWidth to frame.measuredHeight)
    }

    @Test
    fun `a scroll view scrolls no further than its content`() {
        val scroll = ScrollView(context)
        val content = row(LinearLayout.VERTICAL)
        repeat(10) { content.addView(box(50, 30), LinearLayout.LayoutParams(MATCH_PARENT, 30)) }
        scroll.addView(content, ViewGroup.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        scroll.show(100, 120)
        assertEquals(300, content.height)
        scroll.scrollTo(0, 1_000)
        assertEquals(180, scroll.scrollY)
        scroll.scrollTo(0, -50)
        assertEquals(0, scroll.scrollY)
    }

    private fun ViewGroup.touch(action: Int, x: Float, y: Float, time: Long) =
        dispatchTouchEvent(MotionEvent.obtain(0L, time, action, x, y, 0))

    @Test
    fun `a tap clicks the view under it, one that leaves the view does not`() {
        val column = row(LinearLayout.VERTICAL)
        val clicked = ArrayList<String>()
        for (name in listOf("first", "second")) {
            val button = box(100, 40).apply { setOnClickListener { clicked += name } }
            column.addView(button, LinearLayout.LayoutParams(MATCH_PARENT, 40))
        }
        column.show(100, 80)
        assertTrue(column.touch(MotionEvent.ACTION_DOWN, 10f, 50f, 0))
        column.touch(MotionEvent.ACTION_UP, 12f, 52f, 40)
        assertEquals(listOf("second"), clicked)
        column.touch(MotionEvent.ACTION_DOWN, 10f, 10f, 100)
        column.touch(MotionEvent.ACTION_MOVE, 10f, 400f, 110)
        column.touch(MotionEvent.ACTION_UP, 10f, 400f, 120)
        assertEquals(listOf("second"), clicked)
    }

    @Test
    fun `the first button of a group that is chosen lets go of the last one`() {
        val group = RadioGroup(context)
        val buttons = List(3) { RadioButton(context).also(group::addView) }
        buttons[0].isChecked = true
        buttons[2].isChecked = true
        assertEquals(listOf(false, false, true), buttons.map { it.isChecked })
        assertEquals(buttons[2].id, group.checkedRadioButtonId)
    }
}
