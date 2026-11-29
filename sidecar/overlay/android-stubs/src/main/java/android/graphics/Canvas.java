package android.graphics;

@android.annotation.Stub
public class Canvas {
    public Canvas() {}
    /** Android draws into the bitmap; the stubs draw nothing, so the bitmap is not kept. */
    public Canvas(Bitmap bitmap) {}
    public void save() {}
    public void restore() {}
    public void drawColor(int color) {}
    public void drawRect(float left, float top, float right, float bottom, Paint paint) {}
    public void drawCircle(float cx, float cy, float radius, Paint paint) {}
    public void translate(float dx, float dy) {}
    public void scale(float sx, float sy) {}
    public void rotate(float degrees) {}
}
