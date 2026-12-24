package android.util;

/** The name of a property that can be animated. */
@android.annotation.Implemented
public abstract class Property<T, V> {
    private final String name;
    private final Class<V> type;

    public Property(Class<V> type, String name) {
        this.type = type;
        this.name = name;
    }

    public String getName() { return name; }
    public Class<V> getType() { return type; }
    public abstract V get(T object);
    public void set(T object, V value) {}
}
