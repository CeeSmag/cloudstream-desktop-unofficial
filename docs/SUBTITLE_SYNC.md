# Automatic subtitle sync

The player's Subtitles panel can find by itself how far a subtitle file is off. It compares when
people speak with when the lines show, so the language of the film and of the subtitle do not matter.
The one rule: **a shift is applied only when it is proven**; everything else leaves the subtitles as
they are and says why.

## Where the sound comes from

Decided by an experiment with the real libmpv (12 minutes of speech, 1080p at 5 Mbit/s, from a
local HTTP server, player paused at 200 s):

| Way | Result |
|---|---|
| **The player's own cache**: `dump-cache` writes what it already holds, a second mpv without picture and loudspeaker turns the sound into 16 kHz samples | **chosen**. MP4, 131 s of sound (82 MB): 0.04 s to write, 0.30 s to decode, 0.38 s of processor time. Matroska 0.03 + 0.30 s, HLS 0.03 + 0.30 s. The picture never waited longer than 0.03 s. No download, no second connection |
| The same stream opened a second time | A second connection to hosts that allow one or limit requests; streams that can only be read from their start would be read from there. Not needed |
| Another subtitle that is known to be in time | Only a track inside the video is proof, few streams have one, and mpv reads only the track that shows. Another downloaded file proves nothing |

The copy has a clock of its own. Its place in the film is told by where it **ends** (mpv stops at the
first sound packet past the asked end): with MP4, Matroska, HLS and plain sound the copy lay
at most 35 ms from its true place. Where the start is known too, both must agree, or the sound has a hole
and is refused (`player_mpv/src/sound_copy.rs`).

A stream in pieces (HLS, DASH) is held only a minute ahead. While the answer is not proven
the player reads on, up to five minutes, inside the viewer's cache limits, also while paused.

## Why not lapse

[lapse](https://github.com/Schwponaco-org/lapse) 2.6.1 (GPL-3.0, C++) solves the same task well for files on disk,
and its method is the model for ours (see the head of `subtitle_sync`). It does not fit this app: it reads a whole
video file through its own FFmpeg, while this app plays network streams it holds minutes of; it uses up
to 8 threads; it is a 10.6 MB package with onnxruntime and the Visual C++ runtime that would have to be
shipped, sandboxed and updated on two systems. Ours adds one dependency without dependencies of its own
(`earshot`, 75 KB, MIT/Apache-2.0) and works on the samples in memory.
