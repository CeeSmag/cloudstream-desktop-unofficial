package androidx.recyclerview.widget;

/** What changed between two lists. Here every item is simply shown again: only what is in sight is redrawn. */
@android.annotation.Implemented
public class DiffUtil {
    private DiffUtil() {}

    public abstract static class Callback {
        public abstract int getOldListSize();

        public abstract int getNewListSize();

        public abstract boolean areItemsTheSame(int oldItemPosition, int newItemPosition);

        public abstract boolean areContentsTheSame(int oldItemPosition, int newItemPosition);
    }

    public abstract static class ItemCallback<T> {
        public abstract boolean areItemsTheSame(T oldItem, T newItem);

        public abstract boolean areContentsTheSame(T oldItem, T newItem);

        public Object getChangePayload(T oldItem, T newItem) { return null; }
    }

    public static class DiffResult {
        public void dispatchUpdatesTo(RecyclerView.Adapter adapter) { adapter.notifyDataSetChanged(); }
    }

    public static DiffResult calculateDiff(Callback cb) { return new DiffResult(); }
    public static DiffResult calculateDiff(Callback cb, boolean detectMoves) { return new DiffResult(); }
}
