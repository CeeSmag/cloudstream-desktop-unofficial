package android.content.res;

import android.util.StateSet;
import java.util.Arrays;

/** Overlay of the pinned {@code ColorStateList} stub: a colour for each state of a view, first match wins. */
@android.annotation.Implemented
public class ColorStateList {
    private static final int[][] ANY_STATE = {new int[0]};

    private final int[][] states;
    private final int[] colors;

    /** Kept from the pinned stub: a transparent colour. */
    public ColorStateList() {
        this(ANY_STATE, new int[] {0});
    }

    public ColorStateList(int[][] states, int[] colors) {
        this.states = states != null ? states.clone() : ANY_STATE;
        this.colors = colors != null ? colors.clone() : new int[0];
    }

    public static ColorStateList valueOf(int color) {
        return new ColorStateList(ANY_STATE, new int[] {color});
    }

    public int getColorForState(int[] stateSet, int defaultColor) {
        for (int i = 0; i < states.length && i < colors.length; i++) {
            if (StateSet.stateSetMatches(states[i], stateSet != null ? stateSet : StateSet.WILD_CARD)) {
                return colors[i];
            }
        }
        return defaultColor;
    }

    /** The colour for no state in particular, else the first one, as Android picks it. */
    public int getDefaultColor() {
        for (int i = states.length - 1; i > 0; i--) {
            if (i < colors.length && states[i].length == 0) {
                return colors[i];
            }
        }
        return colors.length > 0 ? colors[0] : 0;
    }

    public boolean isStateful() { return states.length > 1 || states.length == 1 && states[0].length > 0; }

    public ColorStateList withAlpha(int alpha) {
        int[] faded = colors.clone();
        for (int i = 0; i < faded.length; i++) {
            faded[i] = (faded[i] & 0x00FFFFFF) | (alpha << 24);
        }
        return new ColorStateList(states, faded);
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof ColorStateList && Arrays.equals(((ColorStateList) other).colors, colors)
            && Arrays.deepEquals(((ColorStateList) other).states, states);
    }

    @Override
    public int hashCode() {
        return Arrays.hashCode(colors) * 31 + Arrays.deepHashCode(states);
    }
}
