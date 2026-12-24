package android.content.res;

import android.graphics.Color;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.util.DisplayMetrics;
import android.util.TypedValue;
import java.io.ByteArrayInputStream;
import java.io.InputStream;
import java.util.List;

/**
 * Overlay of the pinned reference stub. A plugin's own {@code resources} read its archive's
 * {@code resources.arsc} through a {@link DesktopResourceTable}: layouts, drawables, colours, texts
 * and sizes, as Android's do, and {@link NotFoundException} for what is not there. Resources without
 * a table (the app's own) answer from {@link DesktopResourceRegistry} and never throw, as before.
 */
@android.annotation.Implemented
public class Resources {
    private static final int TV_TYPE_COLOR = 0x1c;

    private final DisplayMetrics displayMetrics;
    private final AssetManager assets;
    private final DesktopResourceTable table;

    /** Android's answer to an id that is not a resource. */
    public static class NotFoundException extends RuntimeException {
        public NotFoundException() {}

        public NotFoundException(String name) {
            super(name);
        }
    }

    /** Resources without assets (strings and layouts come from {@link DesktopResourceRegistry}). */
    public Resources() {
        this(new AssetManager());
    }

    public Resources(AssetManager assets) {
        this(assets, null);
    }

    public Resources(AssetManager assets, DesktopResourceTable table) {
        this(assets, table, DisplayMetrics.desktop());
    }

    /** The resources of {@code table} on the screen of {@code base}. */
    Resources(Resources base, DesktopResourceTable table) {
        this(base.assets, table, base.displayMetrics);
    }

    private Resources(AssetManager assets, DesktopResourceTable table, DisplayMetrics metrics) {
        this.assets = assets != null ? assets : new AssetManager();
        this.table = table;
        this.displayMetrics = metrics;
    }

    public final AssetManager getAssets() { return assets; }

    /** The app's theme ({@link DesktopTheme}); there is only one on the desktop. */
    public static class Theme {
        public boolean resolveAttribute(int resid, TypedValue outValue, boolean resolveRefs) {
            Integer color = DesktopTheme.INSTANCE.color(resid);
            if (color == null) {
                return false;
            }
            if (outValue != null) {
                outValue.type = TV_TYPE_COLOR;
                outValue.data = color;
                outValue.resourceId = 0;
            }
            return true;
        }

        public void applyStyle(int resId, boolean force) {}
    }

    public final Theme newTheme() { return new Theme(); }

    private ResourceValue require(int id) {
        ResourceValue value = table.value(id);
        if (value == null) {
            throw missing(id);
        }
        return value;
    }

    private static NotFoundException missing(int id) {
        return new NotFoundException("Resource ID #0x" + Integer.toHexString(id));
    }

    public Drawable getDrawable(int id) { return getDrawable(id, null); }

    public Drawable getDrawable(int id, Theme theme) {
        if (table == null) {
            Integer color = FrameworkResources.INSTANCE.color(id);
            return color != null ? new ColorDrawable(color) : null;
        }
        Drawable drawable = drawableOf(id, table.value(id));
        if (drawable == null) {
            throw missing(id);
        }
        return drawable;
    }

    /** Desktop: the drawable of a value that is a colour or names a file; {@code null} when neither. */
    Drawable drawableOf(int id, ResourceValue value) {
        Integer framework = FrameworkResources.INSTANCE.color(id);
        if (framework != null) {
            return new ColorDrawable(framework);
        }
        if (value == null || table == null && value.type == ResourceValue.STRING) {
            return null;
        }
        if (value.isColor()) {
            return new ColorDrawable(value.data);
        }
        return value.text == null ? null : DrawableInflater.INSTANCE.fromFile(this, table, value.text, table.densityOf(id));
    }

    /** Desktop: the colours of a {@code res/color/...xml} file; {@code null} when it cannot be read. */
    ColorStateList colorsFromFile(String name) {
        byte[] bytes = table != null ? table.file(name) : null;
        BinaryXmlParser parser = bytes != null ? BinaryXmlParser.Companion.of(bytes, table) : null;
        return parser != null ? DrawableInflater.INSTANCE.colors(this, parser) : null;
    }

    public DisplayMetrics getDisplayMetrics() { return displayMetrics; }

    public Configuration getConfiguration() {
        Configuration configuration = new Configuration();
        configuration.screenWidthDp = Math.round(displayMetrics.widthPixels / displayMetrics.density);
        configuration.screenHeightDp = Math.round(displayMetrics.heightPixels / displayMetrics.density);
        configuration.smallestScreenWidthDp = Math.min(configuration.screenWidthDp, configuration.screenHeightDp);
        configuration.densityDpi = displayMetrics.densityDpi;
        return configuration;
    }

    public String getString(int resId) {
        String framework = FrameworkResources.INSTANCE.string(resId);
        if (framework != null) {
            return framework;
        }
        if (table != null) {
            String text = require(resId).asText();
            if (text == null) {
                throw missing(resId);
            }
            return text;
        }
        String res = DesktopResourceRegistry.INSTANCE.getString(resId);
        return res != null ? res : "";
    }

    public String getString(int resId, Object... formatArgs) {
        String format = getString(resId);
        if (format != null && !format.isEmpty() && formatArgs != null && formatArgs.length > 0) {
            try {
                return String.format(format, formatArgs);
            } catch (Exception ignored) {
                return format;
            }
        }
        return format != null ? format : "";
    }

    public CharSequence getText(int id) { return getString(id); }

    public CharSequence getText(int id, CharSequence def) {
        return table != null && table.value(id) == null ? def : getString(id);
    }

    /** There are no plural rules on the desktop: the text for "other", or the first one there is. */
    public String getQuantityString(int id, int quantity, Object... formatArgs) {
        List<ResourceValue> texts = table != null ? table.array(id) : null;
        if (texts == null || texts.isEmpty()) {
            throw missing(id);
        }
        String format = texts.get(quantity == 1 && texts.size() > 1 ? 1 : 0).asText();
        return format == null ? "" : String.format(format, formatArgs);
    }

    public String[] getStringArray(int id) {
        if (table != null) {
            List<ResourceValue> values = arrayOf(id);
            String[] texts = new String[values.size()];
            for (int i = 0; i < texts.length; i++) {
                texts[i] = followed(values.get(i)).asText();
            }
            return texts;
        }
        List<String> list = DesktopResourceRegistry.INSTANCE.getStringArray(id);
        return list != null ? list.toArray(new String[0]) : new String[0];
    }

    private List<ResourceValue> arrayOf(int id) {
        List<ResourceValue> values = table.array(id);
        if (values == null) {
            throw missing(id);
        }
        return values;
    }

    private ResourceValue followed(ResourceValue value) {
        ResourceValue target = value.isReference() ? table.value(value.data) : value;
        return target != null ? target : value;
    }

    public CharSequence[] getTextArray(int id) { return getStringArray(id); }

    public int[] getIntArray(int id) {
        if (table == null) {
            return new int[0];
        }
        List<ResourceValue> values = arrayOf(id);
        int[] numbers = new int[values.size()];
        for (int i = 0; i < numbers.length; i++) {
            numbers[i] = followed(values.get(i)).data;
        }
        return numbers;
    }

    public int getInteger(int id) { return table != null ? require(id).data : 0; }
    public boolean getBoolean(int id) { return table != null && require(id).data != 0; }
    public int getColor(int id) { return getColor(id, null); }

    public int getColor(int id, Theme theme) {
        ColorStateList colors = getColorStateList(id, theme);
        return colors != null ? colors.getDefaultColor() : Color.TRANSPARENT;
    }

    public ColorStateList getColorStateList(int id) { return getColorStateList(id, null); }

    public ColorStateList getColorStateList(int id, Theme theme) {
        Integer framework = FrameworkResources.INSTANCE.color(id);
        if (framework != null) {
            return ColorStateList.valueOf(framework);
        }
        if (table == null) {
            return null;
        }
        ResourceValue value = require(id);
        ColorStateList colors = value.isColor() ? ColorStateList.valueOf(value.data)
            : value.text != null ? colorsFromFile(value.text) : null;
        if (colors == null) {
            throw missing(id);
        }
        return colors;
    }

    public float getDimension(int id) {
        if (table == null) {
            return 0f;
        }
        Float pixels = require(id).pixels(displayMetrics.density, 1f);
        if (pixels == null) {
            throw missing(id);
        }
        return pixels;
    }

    public int getDimensionPixelSize(int id) { return DesktopAttributes.Companion.roundSize(getDimension(id)); }
    public int getDimensionPixelOffset(int id) { return (int) getDimension(id); }

    public XmlResourceParser getLayout(int id) {
        return table != null ? xml(id) : DesktopResourceRegistry.INSTANCE.getLayoutParser(id);
    }

    public XmlResourceParser getXml(int id) {
        return table != null ? xml(id) : DesktopResourceRegistry.INSTANCE.getXmlParser(id);
    }

    private XmlResourceParser xml(int id) {
        String name = require(id).text;
        byte[] bytes = name != null ? table.file(name) : null;
        XmlResourceParser parser = bytes != null ? BinaryXmlParser.Companion.of(bytes, table) : null;
        if (parser == null) {
            throw missing(id);
        }
        return parser;
    }

    public XmlResourceParser getAnimation(int id) { return table != null ? xml(id) : null; }

    public InputStream openRawResource(int id) {
        String name = table != null ? require(id).text : null;
        byte[] bytes = name != null ? table.file(name) : null;
        if (bytes == null) {
            throw missing(id);
        }
        return new ByteArrayInputStream(bytes);
    }

    public int getIdentifier(String name, String defType, String defPackage) {
        if (table != null) {
            return name != null ? table.identifier(name, defType) : 0;
        }
        if ("id".equals(defType) || (name != null && name.startsWith("id/"))) {
            return DesktopResourceRegistry.INSTANCE.resolveId(name.substring(name.indexOf('/') + 1));
        }
        return DesktopResourceRegistry.INSTANCE.resolveId(name != null ? name : "");
    }

    public String getResourceEntryName(int resid) { return nameOf(resid, table != null ? table.entryName(resid) : ""); }
    public String getResourceTypeName(int resid) { return nameOf(resid, table != null ? table.typeName(resid) : "layout"); }

    public String getResourcePackageName(int resid) {
        return nameOf(resid, table != null ? table.packageName(resid) : "com.lagradost.cloudstream3");
    }

    public String getResourceName(int resid) {
        return table == null ? ""
            : getResourcePackageName(resid) + ":" + getResourceTypeName(resid) + "/" + getResourceEntryName(resid);
    }

    private static String nameOf(int id, String name) {
        if (name == null) {
            throw missing(id);
        }
        return name;
    }
}
