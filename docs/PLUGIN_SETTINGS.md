# Plugin settings on the desktop

Status: **live plugin settings UI (`openSettings`) + preference fallback built and verified**, Dec 2 2026.
When a plugin implements `Plugin.openSettings(context)`, the sidecar runs it inside an offscreen
Compose Multiplatform (`ImageComposeScene`) host supporting both Jetpack Compose `ComposeView`
dialogs (rendered edge-to-edge) and classic Android View / `AlertDialog` / `DialogFragment` trees
(adapted `ShadowUiHost`), streaming zlib-compressed RGBA8888 frames to the native Slint
`PluginSettingsSurface` overlay with full pointer, scroll, keyboard, clipboard-paste, and
browser-consent handoff. Plugins without a live UI (or if headless rendering fails) seamlessly fall
back to the generic preference editor (`PluginSettingsDialog`, which is also reachable via the
**Raw settings** utility button).

Some CloudStream plugins do nothing until the viewer sets them up: a server address, an account, an
addon address, or provider toggles and speed tuning. On Android they open their own settings screen
(`Plugin.openSettings`, a `BottomSheetDialogFragment`, `AlertDialog`, or Compose UI). This page
documents both the live offscreen UI host and the fallback preference-scanning editor.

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

## Architecture: Live `openSettings` UI + Preference Fallback

### Live Settings UI (`open_plugin_settings_ui` / `input` / `poll` / `close`)

1. **Android-Compose & View Bridges (sidecar):**
   - `sidecar/cs-sidecar` bundles Compose Multiplatform Desktop (`org.jetbrains.compose` 1.11.1,
     Material 3, Skiko; `-Dskiko.library.path=<data>/skiko` so Skiko extracts inside the OS sandbox
     write-allowlist).
   - Binary bridges resolve the Android-only Compose entry points that real `.cs3` plugins reference:
     `androidx.compose.ui.platform.ComposeView` (+ `ViewCompositionStrategy`), `LocalContext`,
     `androidx.compose.material3.AndroidAlertDialog_androidKt` (`AlertDialog-Oix01E0`), and
     `androidx.compose.ui.viewinterop.AndroidView_androidKt` (shows a safe desktop notice when a
     plugin embeds an Android `WebView` login screen).
   - `android.content.ClipboardManager` + `ClipData` stay strictly in-memory inside the sandbox
     (no silent host clipboard sniffing).
   - `ShadowUiTransform.VERSION = "9"` ensures converted plugin jars rebuild with Compose bytecode
     preserved instead of neutralised.

2. **Offscreen Renderer & Session (`sidecar/settingsui/`):**
   - `PluginSettingsUiSession` invokes `plugin.openSettings(context)` on a dedicated single-thread
     Skia executor and captures the dialog registered via `DialogHost` (`AlertDialog`, `Dialog`,
     `DialogFragment`, or `BottomSheetDialogFragment`).
   - If the dialog root is a `ComposeView`, `ShadowUiHost` renders its `@Composable` lambda
     edge-to-edge inside an offscreen `ImageComposeScene`; otherwise it renders classic Android
     Views (`LinearLayout`, `ScrollView`, `Switch`, `EditText`, `Spinner`, `RadioGroup`, `AlertDialog`,
     etc.) via `ShadowUiHost` / `ShadowUiWidgets` with a dark Material 3 palette.
   - `FrameEncoder` reads straight `RGBA_8888` (`UNPREMUL`) pixels, compresses them with
     `Deflater(BEST_SPEED)`, and Base64-encodes the frame (clamped to `160..960` logical px /
     `1920` physical px). `hasInvalidations()` drives adaptive animation polling.
   - Closing or self-dismissing synchronously flushes any mutated `DesktopDataStore.rawKeyCache`
     entries into SQLite (`KeyValueStore`) and returns `dirty: true` so the app reloads the plugin.
   - Any `Context.startActivity(ACTION_VIEW)` URL is intercepted and returned as `external_url`
     (never auto-opened by the JVM).

3. **Rust Gateway & Worker Pinning (`core_model`, `extension_api`, `extension_runtime`, `app_services`):**
   - `ProviderGateway::{open_settings_ui, input_settings_ui, poll_settings_ui, close_settings_ui}`
     and `ExtensionService` equivalents.
   - `PluginWorkerPool` pins workers with an active settings UI session (`settings_ui_to_path` inside
     `has_open_hook`) so the resident-worker cap never parks a live settings session.
   - `rpc_settings_ui.rs` inflates frames with a bounded 16 MiB cap (zip-bomb protection) and rejects
     non-`http(s)` or oversized dimensions.

4. **Native Slint Surface & Seamless Fallback (`ui_slint`):**
   - `ui/plugin_settings_surface.slint` (`PluginSettingsSurface` global) +
     `bridge/plugin_settings_surface.rs` display the live RGBA frame inside a modal overlay with
     `TouchArea` pointer/scroll forwarding (coalesced pointer moves), `FocusScope` keyboard input,
     adaptive 33 ms animation polling, toast pill, a slim utility bar (**Paste**, **Raw settings**,
     **Close**), a cross-platform quick-paste bar (native Slint `TvTextInput` sending `PasteText`),
     and a safe browser-consent bar (**Open in browser** / **Cancel**) for `external_url` handoffs
     (Option A: strict sandbox, no embedded WebView login).
   - If `open_plugin_settings_ui` returns `mode == None` or fails, the bridge automatically opens
     the generic preference form (`PluginSettingsDialog`).

## Fallback Preference Editor Design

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
  deduplicates keys case-insensitively across preference files (preferring runtime-`seen` and
  stored entries) and makes the fields: label from the key (`apiKey` -> "API key", `addonhub_addon`
  -> "AddonHub addon"), masked when the key looks secret (`password`, `secret`, `api_key`), hidden
  when it is state the plugin keeps for itself (`cookie`, `token`, `user_agent`, `device_id`,
  `cache`, `timestamp`, `domains_json`, `_domains`, `_v<n>`, the registry's own hidden list), then
  the reviewed hints (`plugin_setting_hints.rs`: HomeMedia and AddonHubA today). `form_changes`
  turns what the viewer typed into the minimal list of changes (an emptied text field means "back
  to the plugin's default").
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

- Sidecar: `ComposeBridgeLinkageTest` (Compose Android-bridge JVM descriptors & linkage),
  `PluginSettingsUiSessionTest` (Compose & Android View rendering, pointer/key/paste/resize,
  self-dismiss toast/URL preservation, synchronous SQLDelight flush), `PluginSettingsUiRaceTest`
  (8-thread concurrency), `PluginSettingsScanTest`, `PluginSettingsTest`, `SettingsLogTest` (secret
  values and typed/pasted settings UI text never reach the debug log).
- Rust: `plugin_settings_tests.rs` (labels, secret/hidden rules incl. timestamps & domain JSON,
  cross-file deduplication, hints, change list), `t2_settings_ui_protocol.rs` (RPC framing &
  bounded zlib inflate), `plugin_worker_settings_ui_tests.rs` (worker pinning under resident limit +
  4-thread race test), `plugin_settings_input.rs` & `plugin_settings_surface_tests.rs` (live surface
  lifecycle, URL consent, paste bar, automatic fallback to `PluginSettingsDialog`), `ExtensionService`
  save + reload, `ui_render_tests`.
- Live: `cargo test -p extension_runtime --test t4_plugin_settings -- --ignored` with
  `CS_TEST_HOMEMEDIA_CS3=<HomeMedia.cs3>`.
