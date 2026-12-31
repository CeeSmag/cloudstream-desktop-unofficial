# Plugin settings on the desktop

Status: **a plugin's own settings screens look and work as in the official Android app**, Dec 24 2026,
sign-in pages included on Windows (Dec 25 2026), with a plain list of the stored values for plugins
that have no screen of their own.

A plugin that sets `Plugin.openSettings` draws its settings itself. The official app hands it an
Android activity and gets out of the way. Here the plugin's process has no Android, so the sidecar
brings the parts of Android those screens use: views and their layout rules, themes, drawables, the
plugin's own compiled layouts, icons, colours and texts, dialogs, and Jetpack Compose. The result is
drawn off screen and sent as a picture; clicks, keys and the wheel go the other way.

Some CloudStream plugins do nothing until the viewer sets them up: a server address, an account, an
addon address, or provider toggles and speed tuning. On Android they open their own settings screen
(`Plugin.openSettings`, a `BottomSheetDialogFragment`, `AlertDialog`, or Compose UI). This page
describes how those screens are shown, and the plain list that stands in where there are none.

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
`<data>/sidecar/data/cloudstream.db` (SQLite; trusted plugins: `<data>/sidecar_trusted`, below). Files named like the app's own preferences
(`rebuild_preference`, used by `DataStore.getSharedPrefs`, `settings*`, `*_preferences`) are renamed
to `<plugin internal name>_` for the plugin that calls them. Every read also registers the key, its
type and its default in `PluginSettingsSchemaRegistry`.

## Two data folders: untrusted and trusted plugins

An untrusted plugin runs in the operating system's sandbox, which lets it write to `<data>/sidecar`. A trusted
one runs with the viewer's rights and loads converted code, native libraries and settings from its data folder.
Until both had one of their own, an untrusted plugin that got past the guards of its JVM could leave code there
for the next trusted one to run (`trusted_folder_tests.rs` does it with the real sandbox and a real plugin).

| In the app's data folder | The sandbox may | What it is |
|---|---|---|
| `sidecar/` | read and write | everything of untrusted plugins; nobody else runs, loads or believes anything in it |
| `sidecar_trusted/` | nothing | the same for trusted plugins, and `plugin_homes/`: on which side each plugin's data counts |
| `sidecar_runtime/` | read and run | a copy of Java and the sidecar, only when the installed ones cannot be opened to the sandbox |
| `extensions/` | read | the installed plugins, for both |

**When the trust of a plugin changes:**

1. Everything the plugin has stored, its settings and its own files, is copied to the other folder and then
   deleted from where it was.
2. Settings that other plugins use too are copied but stay for those, and never replace what is already there.
3. Code goes nowhere: converted JARs, native libraries and their stamps are made afresh on the other side.

Whose a setting is: that of the plugins that open its file. `OpenedSettings.kt` notes the files each plugin opens;
those of plugins that have not run since are read from their code. A setting nobody is known to open is copied
towards the trusted side (which may read everything anyway) and never back (it may be another plugin's login).

**How** (`extension_runtime/src/plugin_homes.rs`, `plugin_data_move.rs`): it happens before the plugin's process
starts, at whatever start finds the data on the wrong side: after a trust change, or the first start of a plugin
that was trusted before there were two folders. Two short-lived sidecar processes do it, one with the rights of each
side (`sidecar/plugindata/`), so nothing with the viewer's rights ever opens a file an untrusted plugin may have
made. The data counts on the old side until a complete copy is on the disk; then one note, written whole or not at
all, makes the new side count, and only then the old copy goes. The app may end at any point: the next start begins
again or deletes what is left. If it fails, the plugin does not load, the message says so, and nothing is lost. A
running plugin holds a lock on its data, so another window of the app cannot move them away from it.

Removing a plugin deletes its converted code from both folders. What it stored is kept, as in the official app, for
when it is installed again.

## The plugin's own settings screens

### As in the official app

| Official app | Here |
|---|---|
| Settings button only for plugins that have settings | the same: on the plugin's tile, and beside the provider in Home's provider list and in the top bar |
| The screen opens over the app, darkened behind | the same: only the windows are in the picture, the app darkens and stays visible |
| Phone layout, the app's dark theme | a phone 411 dp wide, as tall as the window allows, drawn up to 1.35 times larger in a tall window |
| Back closes a menu, a page, then the window | Escape, or a click beside the window |
| "Save and restart" restarts the app | only the plugin is loaded anew |
| Links open in the browser | the viewer is asked first |
| The plugin may read the clipboard | Ctrl+V pastes; a "Paste" button of the plugin's makes the app ask first |
| Sign-in pages inside the plugin (WebView) | the same on Windows, with the page's address above it; elsewhere, and without the WebView2 runtime, the viewer is asked to open the page in their own browser |

The other known gaps, met in a few large plugins only: `ConnectivityManager` callbacks, `LiveData`,
the app's own view models, its Android player's events, and loading another plugin file.

### How a screen gets on the screen

1. **Android's part** (`sidecar/overlay/android-stubs`): `View`, `ViewGroup`, the layouts and widgets
   with AOSP's measuring and placing rules, touches, focus and keys; `Dialog`, `AlertDialog`,
   `BottomSheetDialog`, `Activity`; `Drawable`s, `Canvas` and `Paint`; `Handler`, `Looper`,
   animations. Everything runs on one thread, `android.os.DesktopMainThread`, as on Android. Classes
   named `Desktop...` exist only here. They hold no drawing code: `DesktopGraphics` is the seam.
2. **The plugin's resources** (`android/content/res`): `DesktopResourceTable` reads `resources.arsc`
   out of the plugin's archive (`PluginArchiveAssets.readResource`: that table and `res/` only),
   `BinaryXmlParser` its compiled layouts and drawables. Of several variants it takes the one for an
   English phone in dark mode. Every read is checked against the file's size, because the file comes
   from an untrusted plugin.
3. **Compose** (`cs-sidecar`): Compose Multiplatform 1.11.1 with bridges for what only Android has:
   `ComposeView`, `LocalContext`, `AndroidView`, `BackHandler`, `Bitmap.asImageBitmap`, and
   `ComposeKeyCalls` / `AndroidKeyEvents` for key events. `androidx/compose/ui/focus/Focusability.desktop.kt`
   takes the place of Compose's own file, because on a phone a tap does not leave a focus border; it
   works because `cs-sidecar.jar` comes first when the libraries are packed (`scripts/sidecar_runtime.py`).
4. **The picture** (`sidecar/settingsui`): `PluginSettingsUiSession` runs one visit;
   `SettingsScreen` draws every open window (`AndroidWindows`, `AndroidViewTree`) with Skia
   (`SkiaCanvas`, `SkiaText`); `FrameEncoder` sends the part that shows something, and only when it
   changed; `SettingsKeys` brings the keyboard to the window on top; `PrefChanges` writes what was
   changed to the disk before the visit ends.
5. **The app** (`core_model::plugin_settings_ui`, `extension_runtime::rpc_settings_ui`): pictures are
   unpacked with a 16 MiB cap and must lie inside the screen they name. A worker with an open visit is
   never parked. `ui_slint::settings_ui_worker` runs a visit on a thread of its own, so a slow plugin
   never holds up the window; the visits of one plugin take turns. `settings_ui_place` (pure) says
   where the picture goes, `bridge/plugin_settings_surface.rs` and `ui/plugin_settings_surface.slint`
   show it. A plugin whose screen cannot be shown gets the plain list instead.

### Web pages in a plugin's window

Plugins let the viewer sign in on a site's own page: a `WebView` shows it, and the plugin reads the
cookie, a value of the page, or what the page hands to one of the plugin's objects
(`addJavascriptInterface`). The sidecar has no browser, and its sandbox could not start one, so the
pages run in `cloudstream-verify --pages`, the program that also shows the site checks.

```text
WebView, CookieManager, WebStorage (android-stubs)
  -> PluginPages, PluginCookies (cs-sidecar)       a view's wishes become PageCommands
  -> SettingsUiUpdate.pages / pageView             with every answer to the app
  -> settings_ui_worker -> plugin_pages::PageBrowser -> cloudstream-verify --pages
  <- PageEvents, back the same way as SettingsUiInput::Pages
```

- **Where it is seen.** The page is a window without a frame that belongs to the app's window and lies
  exactly on the plugin's web view (`settings_ui_place::page_parts`, `bridge/plugin_settings_pages.rs`).
  It covers everything the app draws, so messages of the plugin go above it, and it makes room at the
  bottom for a question of the app's.
- **Whose page it is.** The first 30 px of the view belong to the app: its bar shows the address *the
  browser* reports, never what the plugin says, whether it is encrypted, and that the plugin can see
  the page. A long name keeps its end, which says whose site it is.
- **What a page may do.** Nothing is clicked or typed for the viewer. Downloads, the camera and the
  like, and saved passwords are off. A second window (some sites open one for another account) opens
  only after a click and has the true address in its title.
- **The viewer's own network is out of reach**, whatever asks for it: a page, a frame, a script, a
  worker, a WebSocket, a call (WebRTC), a redirect, a second window, a page of the plugin's own under any
  name. It is decided where the connection is made: the browser of a plugin has one way out, a guard in
  `cloudstream-verify` (`cloudflare_window/src/home_guard`). The guard looks each name up itself, refuses
  it when one of its addresses is in the viewer's own network, and connects to the very address it
  judged, so a name that leads elsewhere a moment later changes nothing. Without the guard no page opens.
  A proxy the viewer has set in the system stays in use behind it. `CS_PAGES_ALLOW_LOCAL=1` lifts this,
  for tests with local pages only; it is read from the helper's own environment.
- **What is kept.** Every plugin has a browser folder of its own in `<data>/plugin_browser/<plugin>`,
  which plugins cannot read; removing the plugin deletes it. The browser ends with the visit. Before,
  all plugins shared `<data>/plugin_browser/EBWebView`: a plugin takes its profile and the key of its
  cookies along from there the first time, and the last one leaves nothing behind
  (`plugin_pages/src/own_folder.rs`). While an older version still has that profile open, a visit uses
  an empty folder of its own, and the next one tries again.
- **Cookies.** The browser has the real ones and tells all of them whenever one changed;
  `PluginCookies` answers `CookieManager` from that copy at once. Changes of the plugin carry a
  number, so that an older list from the browser never undoes them.

Known limits: a value that a plugin's object returns does not reach the page;
`postUrl` loads the page without the data; `CookieManager` knows the cookies only from the first web page of a plugin's process
on, so a plugin that asks for them while it searches gets what it stored itself or nothing;
`onCreateWindow` is not called, because the browser opens the window itself. On Linux a program cannot
place its window on another one's, so the pages open in the viewer's browser and the plugin does not
hear of the sign-in. A site may refuse to sign anybody in inside an app; that is its decision. Pages do
not use HTTP/3. Behind a proxy of the viewer's, sites load only if it takes `CONNECT` without a sign-in
(no SOCKS), and the proxy looks names up itself, so there a name is judged by what this computer knows of
it. The same plugin's settings open in two windows of the app at once: the second shows no web page.

Try it with `scripts/check_plugin_pages.py <cloudstream-verify.exe>` (Windows, about 15 s).

### Things worth knowing

- **Skiko's files.** Skiko unpacks its native library with `File.createTempFile`, which asks Windows
  about the drive. The sandbox refuses that, so until Dec 24 2026 no plugin window could open in the
  installed app. `DrawingLibrary` unpacks the files itself and tells Skiko where they are.
- **Late windows.** A plugin may take a while before its first window (up to 8 s) and close one
  window before it opens the next (1 s): the visit goes on. The last picture stays for that moment.
- **Busy plugins.** A call from the app waits at most 0.4 s for the main thread. Clicks are not lost,
  and an answer that was ready too late is given to the next call.
- **Converted jars.** `ShadowUiTransform.VERSION = "13"`: raise it with every change of the rewriting.

## The plain list of stored values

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

Shown for a plugin whose own screen cannot be opened, and for every plugin with settings through
"Edit stored values" in its tile's menu (Settings > Plugins): the `PluginSettingsDialog` modal (`ui/plugin_settings_dialog.slint`, global `PluginSettingsDialog`,
bridge `bridge/plugin_settings_dialog.rs`): a field per visible setting (text input, masked for
secrets; a switch for on/off; numbers as text checked on save), the help line under each, Save and
Cancel. Listing and saving run off the UI thread (`background_work`) with a request ticket so a late
answer for another plugin is dropped; while it saves the buttons are off. A plugin whose listing is
empty says so ("This plugin has no settings the app can show") instead of an empty form.
Like the other modals it takes every key first; Escape closes it.

## Phases

1. **Typed values** (built): everything above. HomeMedia and AddonHubA become usable.
2. **Sign-in through a web page** (built for Windows): the plugin's own web view shows the page, see
   "Web pages in a plugin's window". Open: Linux, and plugins that read a header off the page's
   requests (`shouldInterceptRequest`, CartoonSiteB), which the browser does not hand over.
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
- A plugin cannot open the dialog or fill it; only the viewer does.
- A plugin's own screen is a picture inside CloudStream: it cannot cover the app's window or read
  keys while it is closed. It opens no web page and reads no clipboard text without the viewer's yes;
  text handed over is gone from the plugin's clipboard after 3 seconds. Typed and pasted text is
  never logged.

## Tests

- Sidecar, Android's part (`sidecar/overlay/plugin-runtime/src/test`): `ViewLayoutTest`,
  `PluginResourcesTest` (made-up `resources.arsc` and layouts from `BinaryResources.kt`, and damaged
  ones), `DesktopMainThreadTest` (race tests), `ClipboardManagerTest`, `ComposeKeyCallsTest`.
- Sidecar, the visit (`sidecar/cs-sidecar/src/test/kotlin/sidecar/settingsui`):
  `PluginSettingsUiSessionTest` (windows, typing, pasting, clipboard, restart, resizing, busy and late
  plugins), `PluginSettingsUiRaceTest`, `DrawingLibraryTest` (many processes unpack at once), and
  `ComposeBridgeLinkageTest`. The plain list: `PluginSettingsScanTest`, `PluginSettingsTest`,
  `SettingsLogTest` (secret values and typed text never reach the debug log).
- Rust: `settings_ui_worker_tests.rs` and `bridge/plugin_settings_surface_tests.rs` (with race tests),
  `settings_ui_place.rs`, `plugin_settings_input.rs`, `rpc_settings_ui.rs`,
  `t2_settings_ui_protocol.rs`, `plugin_worker_settings_ui_tests.rs` (a visit pins its worker),
  `plugin_settings_tests.rs` (the plain list's labels, secret and hidden rules, change list).
- Live: `cargo test -p extension_runtime --test t4_plugin_settings -- --ignored` with
  `CS_TEST_HOMEMEDIA_CS3=<HomeMedia.cs3>`.
