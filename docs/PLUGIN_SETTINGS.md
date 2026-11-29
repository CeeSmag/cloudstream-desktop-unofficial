# Plugin settings on the desktop

Status: **design accepted; phase 1 (text, number and on/off settings) built and verified**, Nov 29 2026
(Windows: real HomeMedia 10 plugin in the real sidecar, and in the dev app inside the untrusted
AppContainer sandbox: Settings > Extensions > Plugins > Settings listed its 4 values, Save stored the
address and reloaded the plugin). Phases 2 and 3 are not started.

Some CloudStream plugins do nothing until the viewer sets them up: a server address, an account, an
addon address. On Android they open their own settings screen (`Plugin.openSettings`, a
`BottomSheetDialogFragment`, Compose UI). The desktop runtime has no Android UI: those calls are
neutralised or reach ghost classes (`tools/extension_recorder/replies/api_gaps_example-a.md`: Compose
and `AppCompatDialog` ghosts in 22 plugins of one repository). A full check of the example-owner-a
repository (`replies/smoke_example-a.md`) found 8 of 88 video plugins that fail only for this reason.

This page says how a plugin's settings are found, shown, stored and handed to the plugin.

## What the plugins actually do (read from their bytecode)

| Plugin | Settings it reads | Where | Kind |
|---|---|---|---|
| HomeMedia 10 | `url`, `username`, `password`, `apiKey` (`deviceId` it makes itself) | `getSharedPreferences("HomeMedia")`, read on every call | plain text |
| AddonHubA 18 | `addonhub_addon`, `addonhub_addon2` … `addonhub_addon100` | `getSharedPreferences("AddonHubA")` | plain text (a list) |
| AddonHubB 29 | `addonhub_saved_links` (JSON list of `{name, link, type}`), `user_custom_sites` | `"AddonHubB Settings"` and `DataStore.getSharedPrefs` | JSON text |
| CartoonSiteB 15 | `auth_token`, `cf_cookies`, `cf_user_agent`, `cf_webview_enabled` | `"CartoonSiteB"`, read once in `load(Context)` | captured from a WebView |
| AccountSiteA 32 | `ACCOUNTSITEA_LOGIN_COOKIES`, `ACCOUNTSITEA_USER_HASH`, `ACCOUNTSITEA_CF_*` | `DataStore.getSharedPrefs` | captured from a WebView |
| CartoonSiteA 8 | `CARTOONSITEA_CF_COOKIES`, `CARTOONSITEA_CF_USER_AGENT`, `CARTOONSITEA_CF_COOKIE_HOST` | `DataStore.getSharedPrefs` | Cloudflare cookies from a WebView |
| AnimeSiteD 16 | `ANIMESITED_*` device keys, Android Keystore attestation | `DataStore` | cannot work on a PC |
| PlaylistSiteA 8 | none (four fixed playlist addresses) | | **not a settings case**: one playlist answers something that is not M3U |

So there are three different problems behind "open the extension settings":

1. **Typed values** (HomeMedia, AddonHubA, AddonHubB): the viewer knows the value and types it in.
2. **Sign-in through a web page** (CartoonSiteB, AccountSiteA): the plugin opens the site in a WebView,
   lets the viewer log in, and keeps a token or cookies it reads off the page's requests. A text form
   cannot do this; the viewer does not know their own token.
3. **The plugin's own Cloudflare step** (CartoonSiteA, and the `cf_*` keys of CartoonSiteB and AccountSiteA): the
   plugin solves Cloudflare in its own WebView and stores the cookies. The app already solves
   Cloudflare for every plugin request (`cloudflare_bridge`), but these plugins do not ask the app.

AnimeSiteD (hardware key attestation) and PlaylistSiteA (not settings) are out of scope.

All of them keep their values in `SharedPreferences`. In the sidecar that is
`DesktopSharedPreferences` (pinned `android-stubs`) over `DesktopDataStore` (pinned `common`), which
stores each value as JSON under `<file>_<key>` in the `KeyValueStore` table of
`<data>/sidecar/data/cloudstream.db` (SQLite). Files named like the app's own preferences
(`rebuild_preference`, used by `DataStore.getSharedPrefs`, `settings*`, `*_preferences`) are renamed
to `<plugin internal name>_` for the plugin that calls them. Every read also registers the key, its
type and its default in `PluginSettingsSchemaRegistry`.

## Options considered

- **(a) A generic form fed by what the plugin reads.** Works for every plugin of kind 1 without
  per-plugin code; labels are only as good as the key names (`apiKey`, `addonhub_addon`).
- **(b) Render the plugin's own settings UI.** Its UI is Jetpack Compose (HomeMedia, AddonHubA,
  AddonHubB, CartoonSiteB, AccountSiteA, CartoonSiteA all ship a `CsSettingsDialog` Compose kit) or Android Views.
  We would need a Compose runtime on the JVM and a renderer that turns its tree into Slint, plus
  WebView for kind 2. The pinned desktop client tried this for Views (`ShadowUi`, a Compose Desktop
  app); it is large, fragile and gives the plugin a UI channel. **Rejected.**
- **(c) Hand-written forms per plugin.** Best labels, but every plugin update can rename a key and
  someone has to keep up; it does not scale past a handful.

**Decision: (a), with an optional reviewed hints table from (c)** (labels, help text, which keys are
secret or hidden), the way `content_policy`'s `REVIEWED` list refines a generic rule. A plugin without
hints still gets a usable form. Kinds 2 and 3 get their own later phases (below), not a text field.

## Design

### 1. Discovery (sidecar)

New sidecar method `plugin_settings { path }` (`sidecar/cs-sidecar/.../PluginSettings.kt`). For the
plugin loaded from `path` it finds its internal name, class loader and converted `-jvm.jar`
(`ExtensionLoader.plugins`, `classLoaders`, `classLoaderToJar`) and lists settings from two sources:

- **Its code** (`PluginSettingsScan`): ASM reads every method of the plugin's classes and records each
  call to `SharedPreferences.getString/getBoolean/getInt/getLong/getFloat/getStringSet` whose key is a
  string constant (directly, or through a local variable set from one), with the default when that is a
  constant too, and every constant name passed to `Context.getSharedPreferences`. A key is put in the
  file its call or its method opened, else the one its class and nested classes open (a bundled
  library keeps its keys to itself), else the plugin's only file; otherwise it is dropped. This
  lists HomeMedia's four values before the plugin has run once. The pinned client gave up a cruder scan
  because its registry *wrote* the defaults it guessed; this scan only lists, it never writes.
- **What it read** (`PluginSettingsSchemaRegistry`): keys read at run time whose file belongs to the
  plugin (`<internal name>_` or one of the files its code opens). This catches keys built at run time.

Each entry: `file` (the stored prefix, e.g. `HomeMedia_`), `key`, `kind` (`text`, `bool`, `int`,
`long`, `float`, `text_set`), `value` (current JSON or null), `default`, `seen` (read at run time).
Files that libraries bundled into many plugins keep for themselves (example-owner-a's
`example-a_donation_prefs`) are left out.

### 2. Storage (sidecar, unchanged place)

`save_plugin_settings { path, changes: [{file, key, value}] }` writes only keys the listing returned
for that plugin (a reply cannot be used to write another plugin's or the app's keys) and checks the
value against the kind. It writes **synchronously** to `KeyValueStore` and updates `DesktopDataStore`'s
cache: `DesktopDataStore.setKey` persists on a background coroutine, and the app may stop the worker
right after the save (reload, parking), which would lose the write. `value: null` removes the key (the
plugin's default applies again). Values stay where the plugin reads them, so nothing has to be handed
over at load and they survive sidecar restarts and parking. Nothing is copied into the app's own
`cloudstream.db`.

### 3. Hand-over to the plugin

The plugin reads its preferences itself. Plugins that read on every call (HomeMedia) see a change at
once; plugins that read in `load(Context)` (CartoonSiteB) only after a reload, so the app **reloads the
plugin after every save** (unload + load, as a trust change does). In `PluginWorkerPool` both
methods route by the plugin's path; a parked plugin is revived first (a settings call holds a
`WorkerLease`, so it is never parked mid-call).

### 4. App side (Rust)

- `core_model::{PluginSetting, PluginSettingKind, PluginSettingChange}`.
- `ProviderGateway::plugin_settings(path)` / `save_plugin_settings(path, changes)`, default
  `Unavailable` (fakes and other runtimes need nothing); `RpcProviderGateway` and `PluginWorkerPool`
  implement them.
- `app_services::plugin_settings` (pure): `settings_form(internal_name, settings) -> SettingsForm`
  makes the fields: label from the key (`apiKey` -> "API key", `addonhub_addon` -> "AddonHub addon"),
  masked when the key looks secret (`password`, `secret`, `api_key`), hidden when it is state the
  plugin keeps for itself (`cookie`, `token`, `user_agent`, `device_id`, `cache`, `_v<n>`, the
  registry's own hidden list), then the reviewed hints (`plugin_setting_hints.rs`: HomeMedia and
  AddonHubA today). `changes(form, edited)` turns what the viewer typed into the minimal list of
  changes (an emptied text field means "back to the plugin's default").
- `ExtensionService::plugin_settings(&InstalledExtension)` and `save_plugin_settings(..)` (refused for
  a plugin that is not a video plugin, like trust), which reloads the plugin afterwards.

### 5. UI (Slint)

Settings > Extensions > Installed plugins: a **Settings** button on each supported plugin. It opens
the `PluginSettingsDialog` modal (`ui/plugin_settings_dialog.slint`, global `PluginSettingsDialog`,
bridge `bridge/plugin_settings_dialog.rs`): a field per visible setting (text input, masked for
secrets; a switch for on/off; numbers as text checked on save), the help line under each, Save and
Cancel. Listing and saving run off the UI thread (`background_work`) with a request ticket so a late
answer for another plugin is dropped; while it saves the buttons are off. A plugin whose listing is
empty says so ("This plugin has no settings the app can show") instead of an empty form.
Like the other modals it takes every key first; Escape closes it.

## Phases

1. **Typed values** (built): everything above. HomeMedia and AddonHubA become usable.
2. **Sign-in through a web page** (not started): a "Sign in" button for plugins whose hints name a
   login page and the request header or cookie to keep (CartoonSiteB: `Authorization` -> `auth_token`;
   AccountSiteA: the site's cookies -> `ACCOUNTSITEA_LOGIN_COOKIES`). The app opens the page in
   `cloudstream-verify` (already a sandboxed WebView2/WebKitGTK window with cookie readers,
   `browser_cookies.rs`), waits for the named cookie or header, and saves it through
   `save_plugin_settings`. Needs: a header capture in the verify window (it reads cookies today), and
   a hints entry per plugin because the plugin's Kotlin code that does this cannot run.
3. **The plugin's own Cloudflare cookies** (not started): fill `*_CF_COOKIES` / `*_CF_USER_AGENT`
   from the app's saved Cloudflare pass for the plugin's host (`cloudflare_bridge`'s `DiskPassBook`),
   so CartoonSiteA works without its own WebView. Needs the host per plugin (its `mainUrl`) and care that a
   pass only goes to the plugin whose site it is.

Later, if many plugins need it: list editors for `addonhub_addon`, `addonhub_addon2`… and JSON lists
(`addonhub_saved_links`) instead of one text field; a "show all stored values" view for support.

## Safety

- The listing and the save only touch keys of the plugin being configured; the file names come from
  the plugin's own code or its internal name, never from the reply.
- Secrets (passwords, API keys) are typed into masked fields, never logged (the bridge and services log
  keys, not values), and stored where the plugin already stores them (in the clear, as on Android).
- A plugin cannot open the dialog or fill it; only the viewer does, from the Extensions page.

## Tests

- Sidecar: `PluginSettingsScanTest` (the scan on compiled fixture classes: direct constants, a local
  set from a constant, defaults, file attribution, a key built at run time is not listed),
  `PluginSettingsTest` (list + save round trip, refuses unknown keys and wrong kinds, removes on null;
  `CS_TEST_HOMEMEDIA_JAR=<HomeMedia_10-jvm.jar>` adds the real plugin), `SettingsLogTest` (a save's
  values never reach the sidecar's debug log).
- Rust: `plugin_settings_tests.rs` (labels, secret and hidden rules, hints, the change list),
  `rpc_provider_gateway` reply decoding, `plugin_worker_pool_tests` (routing by path, reviving a
  parked plugin, race test: a settings call is never parked), `ExtensionService` save + reload,
  `ui_render_tests` (the dialog loading, filled, saving and empty; `CS_SCREENSHOT_DIR` writes frames).
- Live: `cargo test -p extension_runtime --test t4_plugin_settings -- --ignored` with
  `CS_TEST_HOMEMEDIA_CS3=<HomeMedia.cs3>` loads the real plugin in the real sidecar, lists its settings,
  saves a server address and checks that the plugin's error moves on from "server URL is not
  configured".
