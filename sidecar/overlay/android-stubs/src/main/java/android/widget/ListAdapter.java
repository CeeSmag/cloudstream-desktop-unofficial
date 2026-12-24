package android.widget;

@android.annotation.Implemented
public interface ListAdapter extends Adapter {
    default boolean areAllItemsEnabled() { return true; }

    default boolean isEnabled(int position) { return true; }
}
