package android.widget;

import android.content.Context;
import android.content.res.ColorStateList;
import android.content.res.DesktopAttributes;
import android.content.res.DesktopTheme;
import android.graphics.Canvas;
import android.graphics.DesktopGraphics;
import android.graphics.DesktopText;
import android.graphics.DesktopTextLayout;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.text.Editable;
import android.text.InputFilter;
import android.text.InputType;
import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.TextPaint;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.text.method.LinkMovementMethod;
import android.text.method.MovementMethod;
import android.text.method.PasswordTransformationMethod;
import android.text.method.TransformationMethod;
import android.text.style.ClickableSpan;
import android.util.AttributeSet;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.CopyOnWriteArrayList;

/**
 * Overlay of the pinned {@code TextView} stub: text that is measured, broken into lines, aligned and
 * drawn by AOSP's rules (Apache License 2.0). How wide and tall text is comes from the host
 * ({@link DesktopGraphics#text}).
 */
@android.annotation.Implemented
public class TextView extends View {
    private static final int ANY = Integer.MAX_VALUE;

    /** What {@link #getText} returns; Android's name for it. */
    CharSequence mText = "";
    protected final List<TextWatcher> textWatchers = new CopyOnWriteArrayList<>();

    private final TextPaint paint = new TextPaint(Paint.ANTI_ALIAS_FLAG);
    private CharSequence hint = "";
    private ColorStateList textColor = ColorStateList.valueOf(DesktopTheme.TEXT);
    private ColorStateList hintColor = ColorStateList.valueOf(DesktopTheme.GRAY_TEXT);
    private ColorStateList linkColor = ColorStateList.valueOf(DesktopTheme.ACCENT);
    private int gravity = Gravity.TOP | Gravity.START;
    private int maxLines = ANY;
    private int minLines = 0;
    private int maxWidth = ANY;
    private int maxHeight = ANY;
    private int fixedWidth = -1;
    private int fixedHeight = -1;
    private boolean singleLine = false;
    private boolean scrollsSideways = false;
    private TextUtils.TruncateAt ellipsize;
    private boolean allCaps = false;
    private float lineSpacingExtra = 0f;
    private float lineSpacingMultiplier = 1f;
    private MovementMethod movementMethod;
    private TransformationMethod transformation;
    private InputFilter[] filters = new InputFilter[0];
    private int inputType = InputType.TYPE_NULL;
    private int imeOptions = 0;
    private boolean cursorVisible = true;
    private OnEditorActionListener editorListener;
    private CharSequence error;
    /** Left, top, right, bottom. */
    private final Drawable[] drawables = new Drawable[4];
    private int drawablePadding = 0;
    private ColorStateList drawableTint;
    private DesktopText.Request laidOutFor;
    private DesktopTextLayout laidOut;

    public interface OnEditorActionListener {
        boolean onEditorAction(TextView v, int actionId, KeyEvent event);
    }

    /** What kind of text {@link #getText} returns. */
    public enum BufferType { NORMAL, SPANNABLE, EDITABLE }

    public TextView() {
        this(null);
    }

    public TextView(Context context) {
        this(context, (AttributeSet) null);
    }

    public TextView(Context context, Object attrs) {
        this(context, attrs instanceof AttributeSet ? (AttributeSet) attrs : null);
    }

    public TextView(Context context, Object attrs, int defStyleAttr) {
        this(context, attrs);
    }

    public TextView(Context context, AttributeSet attrs) {
        super(context);
        float density = getResources().getDisplayMetrics().density;
        paint.density = density;
        paint.linkColor = DesktopTheme.ACCENT;
        paint.setTextSize(14f * density);
        paint.setTypeface(Typeface.create(DesktopTheme.APP_FONT, Typeface.NORMAL));
        applyDefaultStyle(density);
        DesktopAttributes values = DesktopAttributes.Companion.of(attrs, getContext());
        if (values != null) {
            applyViewAttributes(values);
            TextAttributes.INSTANCE.apply(this, values);
        }
    }

    public TextView(Context context, AttributeSet attrs, int defStyleAttr) {
        this(context, attrs);
    }

    public TextView(Context context, AttributeSet attrs, int defStyleAttr, int defStyleRes) {
        this(context, attrs);
    }

    /** The look the app's theme gives this widget before the plugin changes it. */
    protected void applyDefaultStyle(float density) {}

    // ---- text ----

    public CharSequence getText() { return mText; }
    public Editable getEditableText() { return mText instanceof Editable ? (Editable) mText : null; }
    public int length() { return mText.length(); }
    public final void setText(CharSequence text) { setText(text, BufferType.NORMAL); }
    public final void setText(int resid) { setText(getResources().getText(resid)); }

    public void setText(CharSequence newText, BufferType type) {
        CharSequence old = mText;
        CharSequence next = filtered(newText != null ? newText : "");
        boolean editable = type == BufferType.EDITABLE || this instanceof EditText;
        mText = editable || next instanceof Spanned ? new SpannableStringBuilder(next) : next.toString();
        announce(old);
        textChanged();
    }

    private CharSequence filtered(CharSequence source) {
        CharSequence kept = source;
        for (InputFilter filter : filters) {
            CharSequence replaced = filter.filter(kept, 0, kept.length(), new SpannableStringBuilder(), 0, 0);
            if (replaced != null) {
                kept = replaced;
            }
        }
        return kept;
    }

    /** Tells the watchers, as one change of the whole text. */
    protected final void announce(CharSequence old) {
        if (textWatchers.isEmpty()) {
            return;
        }
        CharSequence now = mText;
        Editable editable = now instanceof Editable ? (Editable) now : new SpannableStringBuilder(now);
        for (TextWatcher watcher : textWatchers) {
            watcher.beforeTextChanged(old, 0, old.length(), now.length());
        }
        for (TextWatcher watcher : textWatchers) {
            watcher.onTextChanged(now, 0, old.length(), now.length());
        }
        for (TextWatcher watcher : textWatchers) {
            watcher.afterTextChanged(editable);
        }
    }

    protected void textChanged() { requestLayout(); }

    public final void append(CharSequence more) { setText(new SpannableStringBuilder(mText).append(more)); }

    public void addTextChangedListener(TextWatcher watcher) {
        if (watcher != null) {
            textWatchers.add(watcher);
        }
    }

    public void removeTextChangedListener(TextWatcher watcher) { textWatchers.remove(watcher); }
    public CharSequence getHint() { return hint; }

    public final void setHint(CharSequence hint) {
        this.hint = hint != null ? hint : "";
        requestLayout();
    }

    public final void setHint(int resid) { setHint(getResources().getText(resid)); }
    public void setFilters(InputFilter[] filters) { this.filters = filters != null ? filters.clone() : new InputFilter[0]; }
    public InputFilter[] getFilters() { return filters.clone(); }
    public CharSequence getError() { return error; }

    public void setError(CharSequence error) {
        this.error = error;
        invalidate();
    }

    // ---- look ----

    public TextPaint getPaint() { return paint; }
    public int getPaintFlags() { return paint.getFlags(); }

    public void setPaintFlags(int flags) {
        paint.setFlags(flags);
        requestLayout();
    }

    public final ColorStateList getTextColors() { return textColor; }
    public final int getCurrentTextColor() { return textColor.getColorForState(getDrawableState(), textColor.getDefaultColor()); }
    /** Kept from the pinned stub. */
    public int getTextColor() { return getCurrentTextColor(); }
    public void setTextColor(int color) { setTextColor(ColorStateList.valueOf(color)); }

    public void setTextColor(ColorStateList colors) {
        textColor = colors != null ? colors : ColorStateList.valueOf(DesktopTheme.TEXT);
        invalidate();
    }

    public final void setHintTextColor(int color) { setHintTextColor(ColorStateList.valueOf(color)); }

    public final void setHintTextColor(ColorStateList colors) {
        hintColor = colors != null ? colors : ColorStateList.valueOf(DesktopTheme.GRAY_TEXT);
        invalidate();
    }

    public final int getCurrentHintTextColor() { return hintColor.getColorForState(getDrawableState(), hintColor.getDefaultColor()); }
    public int getHintTextColor() { return getCurrentHintTextColor(); }
    public final void setLinkTextColor(int color) { setLinkTextColor(ColorStateList.valueOf(color)); }

    public final void setLinkTextColor(ColorStateList colors) {
        linkColor = colors;
        paint.linkColor = colors.getDefaultColor();
        invalidate();
    }

    public void setHighlightColor(int color) {}
    public void setShadowLayer(float radius, float dx, float dy, int color) {}
    public float getTextSize() { return paint.getTextSize(); }
    public void setTextSize(float size) { setTextSize(TypedValue.COMPLEX_UNIT_SP, size); }

    public void setTextSize(int unit, float size) {
        paint.setTextSize(TypedValue.applyDimension(unit, size, getResources().getDisplayMetrics()));
        requestLayout();
    }

    public Typeface getTypeface() { return paint.getTypeface(); }

    public void setTypeface(Typeface typeface) {
        paint.setTypeface(typeface);
        requestLayout();
    }

    public void setTypeface(Typeface typeface, int style) {
        setTypeface(style == Typeface.NORMAL && typeface == null ? Typeface.DEFAULT : Typeface.create(typeface, style));
    }

    public void setTextAppearance(int resId) {}
    public void setTextAppearance(Context context, int resId) {}
    public void setLetterSpacing(float letterSpacing) {
        paint.setLetterSpacing(letterSpacing);
        requestLayout();
    }

    public float getLetterSpacing() { return paint.getLetterSpacing(); }

    public void setLineSpacing(float add, float mult) {
        lineSpacingExtra = add;
        lineSpacingMultiplier = mult;
        requestLayout();
    }

    public float getLineSpacingExtra() { return lineSpacingExtra; }
    public float getLineSpacingMultiplier() { return lineSpacingMultiplier; }
    public void setIncludeFontPadding(boolean includepad) {}
    public void setElegantTextHeight(boolean elegant) {}
    public void setBreakStrategy(int breakStrategy) {}
    public void setHyphenationFrequency(int hyphenationFrequency) {}
    public void setJustificationMode(int justificationMode) {}

    public void setAllCaps(boolean allCaps) {
        this.allCaps = allCaps;
        requestLayout();
    }

    public boolean isAllCaps() { return allCaps; }
    public int getGravity() { return gravity; }

    public void setGravity(int gravity) {
        int full = gravity;
        if ((full & Gravity.RELATIVE_HORIZONTAL_GRAVITY_MASK) == 0) {
            full |= Gravity.START;
        }
        if ((full & Gravity.VERTICAL_GRAVITY_MASK) == 0) {
            full |= Gravity.TOP;
        }
        this.gravity = full;
        requestLayout();
    }

    // ---- size limits ----

    public void setSingleLine() { setSingleLine(true); }

    public void setSingleLine(boolean singleLine) {
        this.singleLine = singleLine;
        scrollsSideways = singleLine;
        maxLines = singleLine ? 1 : ANY;
        requestLayout();
    }

    public boolean isSingleLine() { return singleLine; }

    public void setMaxLines(int maxLines) {
        this.maxLines = maxLines;
        maxHeight = ANY;
        requestLayout();
    }

    public int getMaxLines() { return maxLines; }

    public void setMinLines(int minLines) {
        this.minLines = minLines;
        requestLayout();
    }

    public void setLines(int lines) {
        maxLines = lines;
        minLines = lines;
        requestLayout();
    }

    public void setMaxWidth(int maxPixels) {
        maxWidth = maxPixels;
        requestLayout();
    }

    public void setMaxHeight(int maxPixels) {
        maxHeight = maxPixels;
        requestLayout();
    }

    public void setWidth(int pixels) {
        fixedWidth = pixels;
        requestLayout();
    }

    public void setHeight(int pixels) {
        fixedHeight = pixels;
        requestLayout();
    }

    public void setEms(int ems) { setWidth(Math.round(ems * paint.getTextSize() * 1.2f)); }
    public void setMaxEms(int ems) { setMaxWidth(Math.round(ems * paint.getTextSize() * 1.2f)); }
    public void setMinEms(int ems) { setMinWidth(Math.round(ems * paint.getTextSize() * 1.2f)); }

    public void setEllipsize(TextUtils.TruncateAt where) {
        ellipsize = where;
        requestLayout();
    }

    public TextUtils.TruncateAt getEllipsize() { return ellipsize; }

    public void setHorizontallyScrolling(boolean whether) {
        scrollsSideways = whether;
        requestLayout();
    }

    // ---- input, kept here as on Android ----

    public void setInputType(int type) {
        inputType = type;
        if (isPassword(type)) {
            setTransformationMethod(PasswordTransformationMethod.getInstance());
        } else if (transformation == PasswordTransformationMethod.getInstance()) {
            setTransformationMethod(null);
        }
        boolean text = (type & InputType.TYPE_MASK_CLASS) == InputType.TYPE_CLASS_TEXT;
        if (this instanceof EditText && text) {
            setSingleLine((type & InputType.TYPE_TEXT_FLAG_MULTI_LINE) == 0);
        }
    }

    private static boolean isPassword(int type) {
        int variation = type & (InputType.TYPE_MASK_CLASS | InputType.TYPE_MASK_VARIATION);
        return variation == (InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD)
            || variation == (InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD)
            || variation == (InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_VARIATION_PASSWORD);
    }

    public void setRawInputType(int type) { inputType = type; }
    public int getInputType() { return inputType; }
    public void setImeOptions(int imeOptions) { this.imeOptions = imeOptions; }
    public int getImeOptions() { return imeOptions; }
    public void setImeActionLabel(CharSequence label, int actionId) {}
    public void setOnEditorActionListener(OnEditorActionListener l) { editorListener = l; }

    /** Desktop: Enter was pressed in the field. Answers whether the plugin handled it. */
    public boolean onEditorAction(int actionCode) {
        return editorListener != null && editorListener.onEditorAction(this, actionCode, null);
    }

    public final TransformationMethod getTransformationMethod() { return transformation; }

    public final void setTransformationMethod(TransformationMethod method) {
        transformation = method;
        requestLayout();
    }

    public final MovementMethod getMovementMethod() { return movementMethod; }
    public final void setMovementMethod(MovementMethod movement) { movementMethod = movement; }
    public final void setAutoLinkMask(int mask) {}
    public final void setLinksClickable(boolean whether) {}
    public void setTextIsSelectable(boolean selectable) {}
    public boolean isTextSelectable() { return false; }
    public void setCursorVisible(boolean visible) {
        cursorVisible = visible;
        invalidate();
    }

    public boolean isCursorVisible() { return cursorVisible; }
    public void setSelectAllOnFocus(boolean selectAllOnFocus) {}
    public int getSelectionStart() { return -1; }
    public int getSelectionEnd() { return -1; }
    public boolean hasSelection() { return getSelectionStart() != getSelectionEnd(); }

    // ---- drawables beside the text ----

    public Drawable[] getCompoundDrawables() { return drawables.clone(); }
    public Drawable[] getCompoundDrawablesRelative() { return drawables.clone(); }

    public void setCompoundDrawables(Drawable left, Drawable top, Drawable right, Drawable bottom) {
        drawables[0] = left;
        drawables[1] = top;
        drawables[2] = right;
        drawables[3] = bottom;
        for (Drawable drawable : drawables) {
            if (drawable != null) {
                drawable.setCallback(this);
                drawable.setState(getDrawableState());
            }
        }
        applyDrawableTint();
        requestLayout();
    }

    public void setCompoundDrawablesRelative(Drawable start, Drawable top, Drawable end, Drawable bottom) {
        setCompoundDrawables(start, top, end, bottom);
    }

    public void setCompoundDrawablesWithIntrinsicBounds(Drawable left, Drawable top, Drawable right, Drawable bottom) {
        for (Drawable drawable : new Drawable[] {left, top, right, bottom}) {
            if (drawable != null) {
                drawable.setBounds(0, 0, drawable.getIntrinsicWidth(), drawable.getIntrinsicHeight());
            }
        }
        setCompoundDrawables(left, top, right, bottom);
    }

    public void setCompoundDrawablesRelativeWithIntrinsicBounds(Drawable start, Drawable top, Drawable end, Drawable bottom) {
        setCompoundDrawablesWithIntrinsicBounds(start, top, end, bottom);
    }

    public void setCompoundDrawablesWithIntrinsicBounds(int left, int top, int right, int bottom) {
        setCompoundDrawablesWithIntrinsicBounds(drawableOf(left), drawableOf(top), drawableOf(right), drawableOf(bottom));
    }

    public void setCompoundDrawablesRelativeWithIntrinsicBounds(int start, int top, int end, int bottom) {
        setCompoundDrawablesWithIntrinsicBounds(start, top, end, bottom);
    }

    private Drawable drawableOf(int id) { return id == 0 ? null : getResources().getDrawable(id, null); }

    public void setCompoundDrawablePadding(int pad) {
        drawablePadding = pad;
        requestLayout();
    }

    public int getCompoundDrawablePadding() { return drawablePadding; }

    public void setCompoundDrawableTintList(ColorStateList tint) {
        drawableTint = tint;
        applyDrawableTint();
    }

    private void applyDrawableTint() {
        for (Drawable drawable : drawables) {
            if (drawable != null && drawableTint != null) {
                drawable.setTintList(drawableTint);
            }
        }
        invalidate();
    }

    private int besideText(int side) {
        Drawable drawable = drawables[side];
        if (drawable == null) {
            return 0;
        }
        return drawablePadding + (side % 2 == 0 ? drawable.getBounds().width() : drawable.getBounds().height());
    }

    public int getCompoundPaddingLeft() { return mPaddingLeft + besideText(0); }
    public int getCompoundPaddingTop() { return mPaddingTop + besideText(1); }
    public int getCompoundPaddingRight() { return mPaddingRight + besideText(2); }
    public int getCompoundPaddingBottom() { return mPaddingBottom + besideText(3); }
    public int getTotalPaddingLeft() { return getCompoundPaddingLeft(); }
    public int getTotalPaddingTop() { return getCompoundPaddingTop() + textOffsetY(); }

    // ---- lines ----

    private CharSequence shown() {
        if (mText.length() == 0) {
            return hint;
        }
        CharSequence shown = transformation != null ? transformation.getTransformation(mText, this) : mText;
        if (!allCaps) {
            return shown;
        }
        return shown instanceof Spanned && shown.toString().toUpperCase(Locale.getDefault()).length() == shown.length()
            ? new SpannableStringBuilder(shown).replaceKeepingSpans(shown.toString().toUpperCase(Locale.getDefault()))
            : shown.toString().toUpperCase(Locale.getDefault());
    }

    private int alignment() {
        switch (getTextAlignment()) {
            case TEXT_ALIGNMENT_CENTER: return Gravity.CENTER_HORIZONTAL;
            case TEXT_ALIGNMENT_TEXT_END:
            case TEXT_ALIGNMENT_VIEW_END: return Gravity.RIGHT;
            case TEXT_ALIGNMENT_TEXT_START:
            case TEXT_ALIGNMENT_VIEW_START: return Gravity.LEFT;
            default: return gravity & Gravity.HORIZONTAL_GRAVITY_MASK;
        }
    }

    /** The lines for this much room, kept until something about them changes. */
    protected final DesktopTextLayout linesFor(int width) {
        TextPaint used = new TextPaint(paint);
        used.set(paint);
        used.setColor(mText.length() == 0 ? getCurrentHintTextColor() : getCurrentTextColor());
        boolean oneLong = scrollsSideways && ellipsize == null;
        boolean cuts = ellipsize != null && ellipsize != TextUtils.TruncateAt.MARQUEE || singleLine && !oneLong;
        DesktopText.Request request = new DesktopText.Request(shown(), used, oneLong && singleLine ? ANY : width, maxLines,
            cuts, alignment(), lineSpacingExtra, lineSpacingMultiplier);
        if (laidOut == null || !request.sameAs(laidOutFor)) {
            laidOut = DesktopGraphics.text().layout(request);
            laidOutFor = request;
        }
        return laidOut;
    }

    protected final int textRoom(int width) { return Math.max(0, width - getCompoundPaddingLeft() - getCompoundPaddingRight()); }

    public int getLineCount() { return linesFor(textRoom(getWidth())).getLineCount(); }

    public int getLineHeight() {
        DesktopTextLayout two = DesktopGraphics.text().layout(
            new DesktopText.Request("x\nx", paint, ANY, 2, false, 0, lineSpacingExtra, lineSpacingMultiplier));
        return two.getLineTop(1);
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        int width = MeasureSpec.getSize(widthMeasureSpec);
        if (MeasureSpec.getMode(widthMeasureSpec) != MeasureSpec.EXACTLY) {
            int wanted = Math.min(desiredWidth(), maxWidth);
            wanted = Math.max(fixedWidth >= 0 ? fixedWidth : wanted, getSuggestedMinimumWidth());
            width = MeasureSpec.getMode(widthMeasureSpec) == MeasureSpec.AT_MOST ? Math.min(width, wanted) : wanted;
        }
        int height = MeasureSpec.getSize(heightMeasureSpec);
        if (MeasureSpec.getMode(heightMeasureSpec) != MeasureSpec.EXACTLY) {
            int wanted = Math.min(desiredHeight(width), maxHeight);
            wanted = Math.max(fixedHeight >= 0 ? fixedHeight : wanted, getSuggestedMinimumHeight());
            height = MeasureSpec.getMode(heightMeasureSpec) == MeasureSpec.AT_MOST ? Math.min(height, wanted) : wanted;
        }
        setMeasuredDimension(width, height);
    }

    private int desiredWidth() {
        int beside = getCompoundPaddingLeft() + getCompoundPaddingRight();
        int own = linesFor(ANY).getWidth() + beside;
        for (int side = 1; side < 4; side += 2) {
            if (drawables[side] != null) {
                own = Math.max(own, drawables[side].getBounds().width() + beside);
            }
        }
        return own;
    }

    private int desiredHeight(int width) {
        int text = linesFor(textRoom(width)).getHeight();
        if (minLines > 1) {
            text = Math.max(text, minLines * getLineHeight());
        }
        for (int side = 0; side < 4; side += 2) {
            if (drawables[side] != null) {
                text = Math.max(text, drawables[side].getBounds().height());
            }
        }
        return text + getCompoundPaddingTop() + getCompoundPaddingBottom();
    }

    /** How far down in its room the text starts, by the vertical gravity. */
    protected final int textOffsetY() {
        int vertical = gravity & Gravity.VERTICAL_GRAVITY_MASK;
        if (vertical == Gravity.TOP) {
            return 0;
        }
        int room = getHeight() - getCompoundPaddingTop() - getCompoundPaddingBottom();
        int text = linesFor(textRoom(getWidth())).getHeight();
        if (text >= room) {
            return 0;
        }
        return vertical == Gravity.BOTTOM ? room - text : (room - text) >> 1;
    }

    @Override
    public int getBaseline() {
        int vertical = gravity & Gravity.VERTICAL_GRAVITY_MASK;
        DesktopTextLayout lines = linesFor(textRoom(getMeasuredWidth()));
        int room = getMeasuredHeight() - getCompoundPaddingTop() - getCompoundPaddingBottom();
        int down = vertical == Gravity.TOP || lines.getHeight() >= room ? 0
            : vertical == Gravity.BOTTOM ? room - lines.getHeight() : (room - lines.getHeight()) >> 1;
        return getCompoundPaddingTop() + down + lines.getBaseline();
    }

    @Override
    protected void drawableStateChanged() {
        super.drawableStateChanged();
        for (Drawable drawable : drawables) {
            if (drawable != null && drawable.isStateful()) {
                drawable.setState(getDrawableState());
            }
        }
    }

    // ---- drawing ----

    @Override
    protected void onDraw(Canvas canvas) {
        drawDrawables(canvas);
        if (shown().length() == 0) {
            return;
        }
        int left = getCompoundPaddingLeft();
        int top = getCompoundPaddingTop();
        int saved = canvas.save();
        // Glyphs may reach out of their line; only what is scrolled or cut must end at the padding.
        if (scrollsSideways || maxLines != ANY) {
            canvas.clipRect(left, 0, getWidth() - getCompoundPaddingRight(), getHeight());
        }
        canvas.drawLayout(linesFor(textRoom(getWidth())), left - hiddenLeft(), top + textOffsetY() - hiddenTop());
        canvas.restoreToCount(saved);
    }

    /** How much of the text is out of sight at the left and top, in a field that is typed in. */
    protected int hiddenLeft() { return 0; }
    protected int hiddenTop() { return 0; }

    private void drawDrawables(Canvas canvas) {
        int across = getWidth() - getCompoundPaddingLeft() - getCompoundPaddingRight();
        int down = getHeight() - getCompoundPaddingTop() - getCompoundPaddingBottom();
        for (int side = 0; side < 4; side++) {
            Drawable drawable = drawables[side];
            if (drawable == null) {
                continue;
            }
            Rect box = drawable.getBounds();
            float x = side == 0 ? mPaddingLeft : side == 2 ? getWidth() - mPaddingRight - box.width()
                : getCompoundPaddingLeft() + (across - box.width()) / 2f;
            float y = side == 1 ? mPaddingTop : side == 3 ? getHeight() - mPaddingBottom - box.height()
                : getCompoundPaddingTop() + (down - box.height()) / 2f;
            int saved = canvas.save();
            canvas.translate(x, y);
            drawable.draw(canvas);
            canvas.restoreToCount(saved);
        }
    }

    // ---- links ----

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        ClickableSpan link = linkAt(event);
        if (link != null) {
            if (event.getActionMasked() == MotionEvent.ACTION_UP) {
                link.onClick(this);
            }
            return true;
        }
        return super.onTouchEvent(event);
    }

    private ClickableSpan linkAt(MotionEvent event) {
        if (!(movementMethod instanceof LinkMovementMethod) || !(mText instanceof Spanned)) {
            return null;
        }
        float x = event.getX() - getCompoundPaddingLeft();
        float y = event.getY() - getTotalPaddingTop();
        DesktopTextLayout lines = linesFor(textRoom(getWidth()));
        if (x < 0 || y < 0 || y > lines.getHeight()) {
            return null;
        }
        int at = lines.getOffsetAt(x, y);
        ClickableSpan[] links = ((Spanned) mText).getSpans(at, at, ClickableSpan.class);
        return links.length > 0 ? links[0] : null;
    }
}
