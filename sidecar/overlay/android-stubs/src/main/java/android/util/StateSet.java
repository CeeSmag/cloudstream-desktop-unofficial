package android.util;

/** Android's rules for comparing the states of a view with what a selector asks for. */
@android.annotation.Implemented
public class StateSet {
    public static final int[] WILD_CARD = new int[0];
    public static final int[] NOTHING = new int[] {0};

    private StateSet() {}

    public static boolean contains(int[] states, int wanted) {
        for (int state : states) {
            if (state == wanted) {
                return true;
            }
        }
        return false;
    }

    /** Whether {@code stateSet} has every wanted state and none of the refused (negative) ones. */
    public static boolean stateSetMatches(int[] wanted, int[] stateSet) {
        for (int one : wanted) {
            if (one > 0 && !contains(stateSet, one) || one < 0 && contains(stateSet, -one)) {
                return false;
            }
        }
        return true;
    }

    public static boolean isWildCard(int[] stateSetOrSpec) {
        return stateSetOrSpec.length == 0 || stateSetOrSpec[0] == 0;
    }
}
