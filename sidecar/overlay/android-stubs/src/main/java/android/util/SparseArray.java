package android.util;

import java.util.ArrayList;
import java.util.TreeMap;

/** Values by number, in the order of the numbers. */
@android.annotation.Implemented
public class SparseArray<E> implements Cloneable {
    private TreeMap<Integer, E> values = new TreeMap<>();

    public SparseArray() {}

    public SparseArray(int initialCapacity) {}

    public E get(int key) { return values.get(key); }
    public E get(int key, E valueIfKeyNotFound) { return values.getOrDefault(key, valueIfKeyNotFound); }
    public void put(int key, E value) { values.put(key, value); }
    public void set(int key, E value) { values.put(key, value); }
    public void append(int key, E value) { values.put(key, value); }
    public void delete(int key) { values.remove(key); }
    public void remove(int key) { values.remove(key); }
    public boolean contains(int key) { return values.containsKey(key); }
    public int size() { return values.size(); }
    public void clear() { values.clear(); }
    public int keyAt(int index) { return new ArrayList<>(values.keySet()).get(index); }
    public E valueAt(int index) { return new ArrayList<>(values.values()).get(index); }
    public int indexOfKey(int key) { return new ArrayList<>(values.keySet()).indexOf(key); }

    @Override
    public SparseArray<E> clone() {
        SparseArray<E> copy = new SparseArray<>();
        copy.values = new TreeMap<>(values);
        return copy;
    }
}
