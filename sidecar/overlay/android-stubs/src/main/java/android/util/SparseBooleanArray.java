package android.util;

import java.util.ArrayList;
import java.util.TreeMap;

@android.annotation.Implemented
public class SparseBooleanArray {
    private final TreeMap<Integer, Boolean> values = new TreeMap<>();

    public boolean get(int key) { return values.getOrDefault(key, false); }
    public boolean get(int key, boolean valueIfKeyNotFound) { return values.getOrDefault(key, valueIfKeyNotFound); }
    public void put(int key, boolean value) { values.put(key, value); }
    public void delete(int key) { values.remove(key); }
    public int size() { return values.size(); }
    public int keyAt(int index) { return new ArrayList<>(values.keySet()).get(index); }
    public boolean valueAt(int index) { return new ArrayList<>(values.values()).get(index); }
    public void clear() { values.clear(); }
}
