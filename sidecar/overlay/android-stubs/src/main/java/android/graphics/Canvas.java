package android.graphics;

@android.annotation.Stub
public class Canvas {
    private int saveDepth = 0;

    public Canvas() {}
    /** Android draws into the bitmap; the stubs draw nothing, so the bitmap is not kept. */
    public Canvas(Bitmap bitmap) {}
    public int save() {
        return ++saveDepth;
    }
    public void restore() {
        if (saveDepth > 0) {
            saveDepth--;
        }
    }
    public void restoreToCount(int saveCount) {
        if (saveCount >= 0 && saveCount <= saveDepth) {
            saveDepth = saveCount;
        }
    }
    public int getSaveCount() {
        return saveDepth;
    }
    public void drawColor(int color) {}
    public void drawRect(float left, float top, float right, float bottom, Paint paint) {}
    public void drawCircle(float cx, float cy, float radius, Paint paint) {}
    public void drawPath(Path path, Paint paint) {}
    public void translate(float dx, float dy) {}
    public void scale(float sx, float sy) {}
    public void rotate(float degrees) {}
}
