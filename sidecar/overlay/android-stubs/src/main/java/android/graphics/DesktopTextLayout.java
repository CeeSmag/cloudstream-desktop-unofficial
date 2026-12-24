package android.graphics;

/** Text already broken into lines, ready to be measured and drawn. Desktop only. */
public interface DesktopTextLayout {
    /** Width of the longest line, rounded up. */
    int getWidth();

    /** Height of all lines, with the room Android leaves above the first and below the last one. */
    int getHeight();

    int getLineCount();

    /** Distance from the top of the layout to the baseline of the first line. */
    int getBaseline();

    /** Distance from the top of the layout to the top of {@code line}. */
    int getLineTop(int line);

    /** The character closest to a point, for links and the text cursor. */
    int getOffsetAt(float x, float y);

    /** The line the cursor is in when it stands before the character {@code offset}. */
    int getLineOf(int offset);

    /** How far from the left the cursor is when it stands before the character {@code offset}. */
    float getCaretX(int offset);
}
