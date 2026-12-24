package android.widget;

import android.database.DataSetObserver;
import android.view.View;
import android.view.ViewGroup;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;

@android.annotation.Implemented
public abstract class BaseAdapter implements ListAdapter, SpinnerAdapter {
    private final List<DataSetObserver> observers = new CopyOnWriteArrayList<>();

    @Override public void registerDataSetObserver(DataSetObserver observer) { observers.add(observer); }
    @Override public void unregisterDataSetObserver(DataSetObserver observer) { observers.remove(observer); }

    public void notifyDataSetChanged() {
        for (DataSetObserver observer : observers) {
            observer.onChanged();
        }
    }

    public void notifyDataSetInvalidated() {
        for (DataSetObserver observer : observers) {
            observer.onInvalidated();
        }
    }

    @Override
    public View getDropDownView(int position, View convertView, ViewGroup parent) {
        return getView(position, convertView, parent);
    }
}
