package android.database;

/** Told when the data behind a list changed. */
@android.annotation.Implemented
public abstract class DataSetObserver {
    public void onChanged() {}
    public void onInvalidated() {}
}
