package android.widget;

import android.content.Context;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.Collections;
import java.util.Comparator;
import java.util.List;

/** Overlay of the pinned stub: one text per object, in Android's own row layouts. */
@android.annotation.Implemented
public class ArrayAdapter<T> extends BaseAdapter {
    private final Context context;
    private final int resource;
    private final int textId;
    private int dropDownResource;
    private final List<T> items;
    private boolean notify = true;

    public ArrayAdapter(Context context, int resource) {
        this(context, resource, 0, new ArrayList<>());
    }

    public ArrayAdapter(Context context, int resource, int textViewResourceId) {
        this(context, resource, textViewResourceId, new ArrayList<>());
    }

    public ArrayAdapter(Context context, int resource, T[] objects) {
        this(context, resource, 0, new ArrayList<>(Arrays.asList(objects)));
    }

    public ArrayAdapter(Context context, int resource, int textViewResourceId, T[] objects) {
        this(context, resource, textViewResourceId, new ArrayList<>(Arrays.asList(objects)));
    }

    public ArrayAdapter(Context context, int resource, List<T> objects) {
        this(context, resource, 0, objects);
    }

    public ArrayAdapter(Context context, int resource, int textViewResourceId, List<T> objects) {
        this.context = context != null ? context : android.content.DesktopContextProvider.INSTANCE.getContext();
        this.resource = resource;
        this.dropDownResource = resource;
        this.textId = textViewResourceId;
        this.items = objects;
    }

    public Context getContext() { return context; }
    @Override public int getCount() { return items.size(); }
    @Override public T getItem(int position) { return items.get(position); }
    @Override public long getItemId(int position) { return position; }
    public int getPosition(T item) { return items.indexOf(item); }
    public void setDropDownViewResource(int resource) { dropDownResource = resource; }
    public void setNotifyOnChange(boolean notifyOnChange) { notify = notifyOnChange; }

    private void changed() {
        if (notify) {
            notifyDataSetChanged();
        }
    }

    public void add(T object) {
        items.add(object);
        changed();
    }

    public void addAll(Collection<? extends T> collection) {
        items.addAll(collection);
        changed();
    }

    @SafeVarargs
    public final void addAll(T... added) {
        Collections.addAll(items, added);
        changed();
    }

    public void insert(T object, int index) {
        items.add(index, object);
        changed();
    }

    public void remove(T object) {
        items.remove(object);
        changed();
    }

    public void clear() {
        items.clear();
        changed();
    }

    public void sort(Comparator<? super T> comparator) {
        items.sort(comparator);
        changed();
    }

    @Override
    public void notifyDataSetChanged() {
        super.notifyDataSetChanged();
        notify = true;
    }

    @Override
    public View getView(int position, View convertView, ViewGroup parent) {
        return row(position, convertView, parent, resource);
    }

    @Override
    public View getDropDownView(int position, View convertView, ViewGroup parent) {
        return row(position, convertView, parent, dropDownResource);
    }

    private View row(int position, View convertView, ViewGroup parent, int layout) {
        View view = convertView != null ? convertView : LayoutInflater.from(context).inflate(layout, parent, false);
        TextView label = textId != 0 ? view.findViewById(textId) : view instanceof TextView ? (TextView) view : null;
        if (label == null) {
            throw new IllegalStateException("ArrayAdapter requires the resource ID to be a TextView");
        }
        T item = getItem(position);
        label.setText(item instanceof CharSequence ? (CharSequence) item : String.valueOf(item));
        return view;
    }
}
