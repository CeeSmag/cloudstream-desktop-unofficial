package com.example.catalog

/*
 * Answer classes of a made-up plugin. In a package of their own that the sandbox does not hand to
 * plugins, so `PluginCollectionReadTest` gets them from the plugin's jar as with a real plugin.
 */

data class CatalogEntry(val id: Int, val title: String, val qualities: List<String>?)

class CatalogResults : ArrayList<CatalogEntry>()

class CatalogByName : LinkedHashMap<String, CatalogEntry>()
