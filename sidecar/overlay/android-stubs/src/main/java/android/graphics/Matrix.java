package android.graphics;

/** A 2D affine transform. The last row is always {@code 0 0 1}: no plugin screen needs perspective. */
@android.annotation.Implemented
public class Matrix {
    public static final int MSCALE_X = 0;
    public static final int MSKEW_X = 1;
    public static final int MTRANS_X = 2;
    public static final int MSKEW_Y = 3;
    public static final int MSCALE_Y = 4;
    public static final int MTRANS_Y = 5;

    /** Row major: scaleX skewX transX / skewY scaleY transY. */
    private final float[] m = {1f, 0f, 0f, 0f, 1f, 0f};

    public Matrix() {}

    public Matrix(Matrix src) {
        set(src);
    }

    public void set(Matrix src) {
        if (src == null) {
            reset();
        } else {
            System.arraycopy(src.m, 0, m, 0, m.length);
        }
    }

    public void reset() { put(1f, 0f, 0f, 0f, 1f, 0f); }

    public boolean isIdentity() {
        return m[0] == 1f && m[1] == 0f && m[2] == 0f && m[3] == 0f && m[4] == 1f && m[5] == 0f;
    }

    private void put(float a, float b, float c, float d, float e, float f) {
        m[0] = a;
        m[1] = b;
        m[2] = c;
        m[3] = d;
        m[4] = e;
        m[5] = f;
    }

    public void setScale(float sx, float sy) { put(sx, 0f, 0f, 0f, sy, 0f); }

    public void setScale(float sx, float sy, float px, float py) {
        put(sx, 0f, px - sx * px, 0f, sy, py - sy * py);
    }

    public void setTranslate(float dx, float dy) { put(1f, 0f, dx, 0f, 1f, dy); }

    public void setRotate(float degrees) { setRotate(degrees, 0f, 0f); }

    public void setRotate(float degrees, float px, float py) {
        double radians = Math.toRadians(degrees);
        float cos = (float) Math.cos(radians);
        float sin = (float) Math.sin(radians);
        put(cos, -sin, px - cos * px + sin * py, sin, cos, py - sin * px - cos * py);
    }

    /** This = {@code other} applied after this. */
    public boolean postConcat(Matrix other) {
        multiply(other.m.clone(), m.clone());
        return true;
    }

    /** This = {@code other} applied before this. */
    public boolean preConcat(Matrix other) {
        multiply(m.clone(), other.m.clone());
        return true;
    }

    private void multiply(float[] a, float[] b) {
        put(a[0] * b[0] + a[1] * b[3], a[0] * b[1] + a[1] * b[4], a[0] * b[2] + a[1] * b[5] + a[2],
            a[3] * b[0] + a[4] * b[3], a[3] * b[1] + a[4] * b[4], a[3] * b[2] + a[4] * b[5] + a[5]);
    }

    private static Matrix scale(float sx, float sy, float px, float py) {
        Matrix matrix = new Matrix();
        matrix.setScale(sx, sy, px, py);
        return matrix;
    }

    private static Matrix translate(float dx, float dy) {
        Matrix matrix = new Matrix();
        matrix.setTranslate(dx, dy);
        return matrix;
    }

    private static Matrix rotate(float degrees, float px, float py) {
        Matrix matrix = new Matrix();
        matrix.setRotate(degrees, px, py);
        return matrix;
    }

    public boolean postScale(float sx, float sy) { return postConcat(scale(sx, sy, 0f, 0f)); }
    public boolean postScale(float sx, float sy, float px, float py) { return postConcat(scale(sx, sy, px, py)); }
    public boolean preScale(float sx, float sy) { return preConcat(scale(sx, sy, 0f, 0f)); }
    public boolean preScale(float sx, float sy, float px, float py) { return preConcat(scale(sx, sy, px, py)); }
    public boolean postTranslate(float dx, float dy) { return postConcat(translate(dx, dy)); }
    public boolean preTranslate(float dx, float dy) { return preConcat(translate(dx, dy)); }
    public boolean postRotate(float degrees) { return postConcat(rotate(degrees, 0f, 0f)); }
    public boolean postRotate(float degrees, float px, float py) { return postConcat(rotate(degrees, px, py)); }
    public boolean preRotate(float degrees) { return preConcat(rotate(degrees, 0f, 0f)); }
    public boolean preRotate(float degrees, float px, float py) { return preConcat(rotate(degrees, px, py)); }

    /** Android's nine values, the last row being {@code 0 0 1}. */
    public void getValues(float[] values) {
        System.arraycopy(m, 0, values, 0, 6);
        values[6] = 0f;
        values[7] = 0f;
        values[8] = 1f;
    }

    public void setValues(float[] values) {
        put(values[0], values[1], values[2], values[3], values[4], values[5]);
    }

    /** {@code points}: x, y pairs, changed in place. */
    public void mapPoints(float[] points) {
        for (int i = 0; i + 1 < points.length; i += 2) {
            float x = points[i];
            float y = points[i + 1];
            points[i] = m[0] * x + m[1] * y + m[2];
            points[i + 1] = m[3] * x + m[4] * y + m[5];
        }
    }

    /** Sets {@code inverse} to undo this. {@code false} (and no change) when this cannot be undone. */
    public boolean invert(Matrix inverse) {
        float det = m[0] * m[4] - m[1] * m[3];
        if (det == 0f || Float.isNaN(det)) {
            return false;
        }
        inverse.put(m[4] / det, -m[1] / det, (m[1] * m[5] - m[4] * m[2]) / det,
            -m[3] / det, m[0] / det, (m[3] * m[2] - m[0] * m[5]) / det);
        return true;
    }
}
