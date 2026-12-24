package androidx.recyclerview.widget;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/** An adapter that is given its whole list at once. */
@android.annotation.Implemented
public abstract class ListAdapter<T, VH extends RecyclerView.ViewHolder> extends RecyclerView.Adapter<VH> {
    private List<T> items = Collections.emptyList();

    protected ListAdapter(DiffUtil.ItemCallback<T> diffCallback) {}

    public void submitList(List<T> list) { submitList(list, null); }

    public void submitList(List<T> list, Runnable commitCallback) {
        List<T> before = items;
        items = list != null ? Collections.unmodifiableList(new ArrayList<>(list)) : Collections.emptyList();
        notifyDataSetChanged();
        onCurrentListChanged(before, items);
        if (commitCallback != null) {
            commitCallback.run();
        }
    }

    protected T getItem(int position) { return items.get(position); }
    @Override public int getItemCount() { return items.size(); }
    public List<T> getCurrentList() { return items; }
    public void onCurrentListChanged(List<T> previousList, List<T> currentList) {}
}
