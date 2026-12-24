package android.graphics;

import java.util.Objects;

/** Overlay of the pinned {@code Paint} stub: keeps how to draw, for the host's canvas to read. */
@android.annotation.Implemented
public class Paint {
    public static final int ANTI_ALIAS_FLAG = 0x01;
    public static final int FILTER_BITMAP_FLAG = 0x02;
    public static final int DITHER_FLAG = 0x04;
    public static final int UNDERLINE_TEXT_FLAG = 0x08;
    public static final int STRIKE_THRU_TEXT_FLAG = 0x10;
    public static final int FAKE_BOLD_TEXT_FLAG = 0x20;

    public enum Style { FILL, STROKE, FILL_AND_STROKE }

    public enum Join { MITER, ROUND, BEVEL }

    public enum Cap { BUTT, ROUND, SQUARE }

    public enum Align { LEFT, CENTER, RIGHT }

    private int flags;
    private int color = Color.BLACK;
    private Style style = Style.FILL;
    private Join join = Join.MITER;
    private Cap cap = Cap.BUTT;
    private Align align = Align.LEFT;
    private float strokeWidth = 0f;
    private float textSize = 12f;
    private float letterSpacing = 0f;
    private Typeface typeface = Typeface.DEFAULT;
    private ColorFilter colorFilter;
    private Shader shader;
    private float[] dashes;

    public Paint() {
        this(0);
    }

    public Paint(int flags) {
        this.flags = flags;
    }

    public Paint(Paint other) {
        set(other);
    }

    public void set(Paint other) {
        if (other == null) {
            return;
        }
        flags = other.flags;
        color = other.color;
        style = other.style;
        join = other.join;
        cap = other.cap;
        align = other.align;
        strokeWidth = other.strokeWidth;
        textSize = other.textSize;
        letterSpacing = other.letterSpacing;
        typeface = other.typeface;
        colorFilter = other.colorFilter;
        shader = other.shader;
        dashes = other.dashes;
    }

    public void reset() { set(new Paint()); }

    /** Whether text laid out with either paint looks the same. Desktop only. */
    boolean sameTextAs(Paint other) {
        return flags == other.flags && color == other.color && textSize == other.textSize
            && letterSpacing == other.letterSpacing && Objects.equals(typeface, other.typeface);
    }

    public int getFlags() { return flags; }
    public void setFlags(int flags) { this.flags = flags; }

    private void setFlag(int flag, boolean on) {
        flags = on ? flags | flag : flags & ~flag;
    }

    public void setAntiAlias(boolean aa) { setFlag(ANTI_ALIAS_FLAG, aa); }
    public final boolean isAntiAlias() { return (flags & ANTI_ALIAS_FLAG) != 0; }
    public void setUnderlineText(boolean on) { setFlag(UNDERLINE_TEXT_FLAG, on); }
    public final boolean isUnderlineText() { return (flags & UNDERLINE_TEXT_FLAG) != 0; }
    public void setStrikeThruText(boolean on) { setFlag(STRIKE_THRU_TEXT_FLAG, on); }
    public final boolean isStrikeThruText() { return (flags & STRIKE_THRU_TEXT_FLAG) != 0; }
    public void setFakeBoldText(boolean on) { setFlag(FAKE_BOLD_TEXT_FLAG, on); }
    public final boolean isFakeBoldText() { return (flags & FAKE_BOLD_TEXT_FLAG) != 0; }
    public void setFilterBitmap(boolean on) { setFlag(FILTER_BITMAP_FLAG, on); }
    public void setDither(boolean on) { setFlag(DITHER_FLAG, on); }

    public void setColor(int color) { this.color = color; }
    public int getColor() { return color; }
    public void setAlpha(int alpha) { color = (color & 0x00FFFFFF) | (alpha << 24); }
    public int getAlpha() { return color >>> 24; }
    public void setARGB(int a, int r, int g, int b) { color = Color.argb(a, r, g, b); }
    public Style getStyle() { return style; }
    public void setStyle(Style style) { this.style = style != null ? style : Style.FILL; }
    public float getStrokeWidth() { return strokeWidth; }
    public void setStrokeWidth(float width) { strokeWidth = Math.max(0f, width); }
    public Join getStrokeJoin() { return join; }
    public void setStrokeJoin(Join join) { this.join = join != null ? join : Join.MITER; }
    public Cap getStrokeCap() { return cap; }
    public void setStrokeCap(Cap cap) { this.cap = cap != null ? cap : Cap.BUTT; }
    public void setStrokeMiter(float miter) {}
    public Shader getShader() { return shader; }

    public Shader setShader(Shader shader) {
        this.shader = shader;
        return shader;
    }

    public ColorFilter getColorFilter() { return colorFilter; }

    public ColorFilter setColorFilter(ColorFilter filter) {
        this.colorFilter = filter;
        return filter;
    }

    /** Lengths of the dashes of a stroke, or {@code null} for a full line. Desktop only. */
    public float[] getDashes() { return dashes; }
    public void setDashes(float[] dashes) { this.dashes = dashes; }

    public float getTextSize() { return textSize; }
    public void setTextSize(float size) { textSize = Math.max(0f, size); }
    public float getLetterSpacing() { return letterSpacing; }
    public void setLetterSpacing(float spacing) { letterSpacing = spacing; }
    public Typeface getTypeface() { return typeface; }

    public Typeface setTypeface(Typeface typeface) {
        this.typeface = typeface != null ? typeface : Typeface.DEFAULT;
        return typeface;
    }

    public Align getTextAlign() { return align; }
    public void setTextAlign(Align align) { this.align = align != null ? align : Align.LEFT; }

    DesktopTextLayout layoutOneLine(CharSequence text) {
        return DesktopGraphics.text().layout(
            new DesktopText.Request(text, this, Integer.MAX_VALUE, 1, false, 0, 0f, 1f));
    }

    public float measureText(String text) { return layoutOneLine(text).getWidth(); }

    public float measureText(String text, int start, int end) {
        return measureText(text.substring(start, end));
    }

    public float measureText(CharSequence text, int start, int end) {
        return measureText(text.subSequence(start, end).toString());
    }

    public void getTextBounds(String text, int start, int end, Rect bounds) {
        DesktopTextLayout layout = layoutOneLine(text.substring(start, end));
        bounds.set(0, -layout.getBaseline(), layout.getWidth(), layout.getHeight() - layout.getBaseline());
    }

    public float ascent() { return -layoutOneLine("x").getBaseline(); }

    public float descent() {
        DesktopTextLayout line = layoutOneLine("x");
        return line.getHeight() - line.getBaseline();
    }
}
