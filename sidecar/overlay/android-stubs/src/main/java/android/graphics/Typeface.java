package android.graphics;

import java.util.Objects;

/** Overlay of the pinned {@code Typeface} stub: keeps which font was asked for, for the host to find. */
@android.annotation.Implemented
public class Typeface {
    public static final int NORMAL = 0;
    public static final int BOLD = 1;
    public static final int ITALIC = 2;
    public static final int BOLD_ITALIC = 3;

    public static final Typeface DEFAULT = new Typeface("sans-serif", 400, false);
    public static final Typeface DEFAULT_BOLD = new Typeface("sans-serif", 700, false);
    public static final Typeface SANS_SERIF = new Typeface("sans-serif", 400, false);
    public static final Typeface SERIF = new Typeface("serif", 400, false);
    public static final Typeface MONOSPACE = new Typeface("monospace", 400, false);

    private final String family;
    private final int weight;
    private final boolean italic;

    private Typeface(String family, int weight, boolean italic) {
        this.family = family;
        this.weight = weight;
        this.italic = italic;
    }

    /** The family without its weight: {@code sans-serif}, {@code serif}, {@code monospace}... Desktop only. */
    public String getFamily() { return family; }

    public int getWeight() { return weight; }
    public final boolean isBold() { return weight >= 600; }
    public final boolean isItalic() { return italic; }
    public int getStyle() { return (isBold() ? BOLD : NORMAL) | (italic ? ITALIC : NORMAL); }

    /** Android's family names carry weights: {@code sans-serif-medium} is {@code sans-serif} at 500. */
    public static Typeface create(String familyName, int style) {
        String name = familyName != null ? familyName : "sans-serif";
        String[] suffixes = {"-thin", "-light", "-medium", "-black"};
        int[] weights = {100, 300, 500, 900};
        for (int i = 0; i < suffixes.length; i++) {
            if (name.endsWith(suffixes[i])) {
                String base = name.substring(0, name.length() - suffixes[i].length());
                return create(new Typeface(base, weights[i], false), style);
            }
        }
        return create(new Typeface(name, 400, false), style);
    }

    public static Typeface create(Typeface family, int style) {
        Typeface base = family != null ? family : DEFAULT;
        int weight = (style & BOLD) != 0 ? Math.max(700, Math.min(1000, base.weight + 300))
            : base.weight >= 600 ? 400 : base.weight;
        return new Typeface(base.family, weight, (style & ITALIC) != 0);
    }

    public static Typeface create(Typeface family, int weight, boolean italic) {
        Typeface base = family != null ? family : DEFAULT;
        return new Typeface(base.family, Math.max(1, Math.min(1000, weight)), italic);
    }

    public static Typeface defaultFromStyle(int style) {
        return create(DEFAULT, style);
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof Typeface && ((Typeface) other).family.equals(family)
            && ((Typeface) other).weight == weight && ((Typeface) other).italic == italic;
    }

    @Override
    public int hashCode() {
        return Objects.hash(family, weight, italic);
    }
}
