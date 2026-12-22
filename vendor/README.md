# Changed copies of outside crates

| Folder | From | Why it is here |
|---|---|---|
| `glutin/` | [glutin 0.32.3](https://crates.io/crates/glutin/0.32.3), Apache-2.0 (`glutin/LICENSE`) | On Windows, Slint's window can be drawn by ANGLE with an alpha channel, so the video is shown behind it without passing through it |

`[patch.crates-io]` in the root `Cargo.toml` puts the copy in place of the published crate, for Slint
too. Every change is marked `CloudStream change`; the bulk is one new file,
`glutin/src/api/egl/composition.rs`. Nothing changes until `composition::use_library` is called
(`crates/video_layer`), and nothing changes on Linux.

**To update:** copy the new version over the folder, put the marked changes back, and build
`crates/video_layer`: it does not compile without them.
