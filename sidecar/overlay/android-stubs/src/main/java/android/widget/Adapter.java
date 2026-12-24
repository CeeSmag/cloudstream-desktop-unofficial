package android.widget;

import android.view.View;
import android.view.ViewGroup;

/** Rows for a list or a drop-down. */
@android.annotation.Implemented
public interface Adapter {
    int IGNORE_ITEM_VIEW_TYPE = -1;

    int getCount();

    Object getItem(int position);

    long getItemId(int position);

    View getView(int position, View convertView, ViewGroup parent);

    default boolean hasStableIds() { return false; }

    default int getItemViewType(int position) { return 0; }

    default int getViewTypeCount() { return 1; }

    default boolean isEmpty() { return getCount() == 0; }

    default void registerDataSetObserver(android.database.DataSetObserver observer) {}

    default void unregisterDataSetObserver(android.database.DataSetObserver observer) {}
}
