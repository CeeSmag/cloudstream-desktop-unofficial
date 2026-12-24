# video_layer

Shows a player's own picture surface behind the app's window on Windows, so a video goes from the
decoder to the screen without passing through the app: no copy, no redraw of the window for every
picture, and a busy interface cannot hold the video up.

## How it works

1. `draw_window_with_angle(folder)`, called before the window is made, names the `libEGL.dll` and
   `libGLESv2.dll` (ANGLE: OpenGL ES on Direct3D 11) in `folder`. Slint then draws the window with
   them, on a surface with an alpha channel that Windows composes (`vendor/glutin`).
2. mpv presents on a surface of its own (`player_mpv::direct_output`).
3. `direct_video_host()` puts that surface below the window's own drawing
   (`windows_layer.rs`, DirectComposition). `ui_slint::bridge::direct_video` makes the window's
   background see-through while a video is shown.

`pc_decoders()` tells which videos the graphics card decodes (`decoders.rs`, asked once from
Direct3D 11 in `windows_decoders.rs`), so the stream check can prefer those. A PC that does not say
ranks nothing down.

## When it does not work

| What is missing | What happens |
|---|---|
| Linux, or the ANGLE files | The graphics driver draws the window; the video is a texture in it |
| ANGLE cannot start or compose | The same: `is_usable()` stays false |
| mpv has no such surface, or Windows refuses it | The player moves to the texture, then to memory, during the video. Direct video stays off until the app starts again |

`CS_WINDOW_LIBRARY=driver` leaves ANGLE out; `CS_VIDEO_RENDERER=texture` keeps ANGLE but not direct
video.

## Rules

- `unsafe` only in `windows_layer.rs` (runs on the window's thread) and `windows_decoders.rs`.
- The library is loaded by its full path, never by name.

## Testing

```bash
cargo test -p video_layer                  # add -- --ignored to ask this PC's graphics card
python scripts/measure_player.py <cloudstream.exe> <clip> --picture shown.png
```
