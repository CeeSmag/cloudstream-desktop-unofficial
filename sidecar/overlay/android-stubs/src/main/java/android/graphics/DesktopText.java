package android.graphics;

/**
 * Measures and breaks text. Desktop only. The host installs its own ({@link DesktopGraphics}); without
 * one a fixed-width stand-in is used, so layout rules can be tested without fonts.
 */
public interface DesktopText {
    DesktopTextLayout layout(Request request);

    /** One piece of text to lay out. Immutable; also the key layouts are cached under. */
    final class Request {
        public final CharSequence text;
        public final Paint paint;
        /** Room for a line in pixels, or {@link Integer#MAX_VALUE} for no limit. */
        public final int maxWidth;
        public final int maxLines;
        public final boolean ellipsize;
        /** {@link android.view.Gravity} bits; only the horizontal ones matter here. */
        public final int gravity;
        public final float lineSpacingExtra;
        public final float lineSpacingMultiplier;

        public Request(CharSequence text, Paint paint, int maxWidth, int maxLines, boolean ellipsize,
                int gravity, float lineSpacingExtra, float lineSpacingMultiplier) {
            this.text = text != null ? text : "";
            this.paint = new Paint(paint);
            this.maxWidth = Math.max(0, maxWidth);
            this.maxLines = Math.max(1, maxLines);
            this.ellipsize = ellipsize;
            this.gravity = gravity;
            this.lineSpacingExtra = lineSpacingExtra;
            this.lineSpacingMultiplier = lineSpacingMultiplier;
        }

        /** Whether this request would give the same lines and colours as {@code other}. */
        public boolean sameAs(Request other) {
            return other != null && text == other.text && maxWidth == other.maxWidth
                && maxLines == other.maxLines && ellipsize == other.ellipsize && gravity == other.gravity
                && lineSpacingExtra == other.lineSpacingExtra
                && lineSpacingMultiplier == other.lineSpacingMultiplier && paint.sameTextAs(other.paint);
        }
    }

    /** Every character is half as wide as the text size; lines break after a fixed number of characters. */
    final class FixedWidth implements DesktopText {
        @Override
        public DesktopTextLayout layout(Request request) {
            float size = request.paint.getTextSize();
            int length = request.text.length();
            int perLine = request.maxWidth == Integer.MAX_VALUE || size <= 0
                ? Integer.MAX_VALUE : Math.max(1, (int) (request.maxWidth / (size / 2)));
            int[] lines = countLines(request.text, perLine);
            int count = Math.min(lines[0], request.maxLines);
            int width = (int) Math.ceil(Math.min(lines[1], length) * size / 2);
            int lineHeight = Math.round(size * 1.2f * request.lineSpacingMultiplier + request.lineSpacingExtra);
            return new Fixed(width, lineHeight, count, Math.round(size), size / 2, perLine);
        }

        private static int[] countLines(CharSequence text, int perLine) {
            int lines = 1;
            int current = 0;
            int longest = 0;
            for (int i = 0; i < text.length(); i++) {
                boolean newline = text.charAt(i) == '\n';
                if (newline || current == perLine) {
                    lines++;
                    current = 0;
                }
                if (!newline) {
                    current++;
                    longest = Math.max(longest, current);
                }
            }
            return new int[] {lines, longest};
        }
    }

    /** What {@link FixedWidth} returns. */
    final class Fixed implements DesktopTextLayout {
        private final int width;
        private final int lineHeight;
        private final int lines;
        private final int baseline;
        private final float charWidth;
        private final int perLine;

        Fixed(int width, int lineHeight, int lines, int baseline, float charWidth, int perLine) {
            this.width = width;
            this.lineHeight = lineHeight;
            this.lines = lines;
            this.baseline = baseline;
            this.charWidth = charWidth;
            this.perLine = perLine;
        }

        @Override public int getWidth() { return width; }
        @Override public int getHeight() { return lineHeight * lines; }
        @Override public int getLineCount() { return lines; }
        @Override public int getBaseline() { return baseline; }
        @Override public int getLineTop(int line) { return lineHeight * line; }

        @Override
        public int getOffsetAt(float x, float y) {
            int line = lineHeight <= 0 ? 0 : Math.max(0, Math.min(lines - 1, (int) (y / lineHeight)));
            int column = charWidth <= 0 ? 0 : Math.max(0, Math.round(x / charWidth));
            return perLine == Integer.MAX_VALUE ? column : line * perLine + Math.min(column, perLine);
        }

        @Override public int getLineOf(int offset) { return perLine == Integer.MAX_VALUE ? 0 : Math.min(lines - 1, offset / perLine); }
        @Override public float getCaretX(int offset) { return (offset - (perLine == Integer.MAX_VALUE ? 0 : getLineOf(offset) * perLine)) * charWidth; }
    }
}
