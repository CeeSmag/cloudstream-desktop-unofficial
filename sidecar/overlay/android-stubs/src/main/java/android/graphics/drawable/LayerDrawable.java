package android.graphics.drawable;

@android.annotation.Stub
public class LayerDrawable extends Drawable {
    private final Drawable[] layers;

    public LayerDrawable(Drawable[] layers) {
        this.layers = layers != null ? layers.clone() : new Drawable[0];
    }

    public int getNumberOfLayers() {
        return layers.length;
    }

    public Drawable getDrawable(int index) {
        if (index < 0 || index >= layers.length) {
            return null;
        }
        return layers[index];
    }
}
