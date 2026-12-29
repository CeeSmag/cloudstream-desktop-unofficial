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

## When a shift counts as proven

`subtitle_sync::judge` compares every shift up to 90 s either way and moves the subtitles only when all of
these hold; the numbers are at the top of `verdict.rs`:

- at least 15 lines show where people talk;
- the best shift stands out by 8 deviations from all others, and by 3 from the next best;
- 60 % of the groups of lines and two of three thirds of the sound find the same shift on their own;
- no other speed (25 against 24 or 23.976 pictures a second) fits better.

Doubt means refusing: the limits are set above everything another film's file reached on made-up
scenes, and are to be checked, not loosened, once real films are measured.

## What the viewer gets

Subtitles panel → "Automatic sync" (key Y), or the button in the Timing panel. The video stops, the panel
says what happens and has Cancel (Esc does the same), and the video goes on if it ran before. A sync ends after 40 s
at the latest. Its answer is the ordinary subtitle delay: the steps, Reset and "stays for another source,
gone with the next video" work on it as before. A step by hand, another source or video, or leaving the panel ends a
sync, and its late answer is dropped (one number per sync, `app_services/src/subtitle_timing.rs`).

Not offered, with the reason in the panel: subtitles inside the video (the app has no file with their times). Refused, with
the reason: live channels, files for another speed, too little talk, no clear match.

## How often it is right

**Not proven on real films, nor with Arabic speech.** No recording was at hand; the test for it is ready
(below). What was measured is speech of a computer voice: 3 scenes of 12 minutes, each clean and with
noise, music or other people's talk mixed in, files off by up to a minute, lines that start early or stay on
too long. The tries share these 3 scenes, so they are far from independent cases.

| Sound heard | Right within 200 ms (noise, music; 1 080 tries) | Refused | Wrong |
|---|---|---|---|
| 2 minutes | 74 % | 26 % | 0 |
| 3 minutes | 97 % | 3 % | 0 |
| 5 minutes | 99 % | 1 % | 0 |

- A minute of sound holds too few lines and is refused nearly always.
- With files and scenes cut at random (the file ends, or nobody talks for a while): 28, 47 and 68 % right, the rest
  refused, 0 wrong.
- Others talking about as loudly as the actors: nearly always refused, 0 wrong.
- Another film's file, also cut at random: 0 of 153 600 tries moved it. It reached 6.5 where 8 is asked.
- Arabic texts in UTF-8, UTF-16 and Windows-1256, with marks for right to left and Arabic punctuation, keep all
  their lines, and every stretch of two minutes or more was right. Only the times and "is this spoken" are used.

Real films, in minutes, once there are some: put `<film>.mp4` and `<film>.<language>.srt` (in time) into a folder and run

`CS_SYNC_FILMS=<folder> CS_LIBMPV_PATH=<libmpv> cargo test -p app_shell --test t4_sync_accuracy -- --ignored --nocapture`

It listens through the real player, tries every stretch with the film's own file, the other films' files, other
speeds and another cut, prints right, refused and wrong apart, and fails on one wrong shift.

## What it costs

A sync with the real libmpv, video stopped, four shifts each, three runs (Ryzen 7 7800X3D, test build; the player's own
share is included):

| Stream | Time to the answer | Processor time | Extra memory at the most |
|---|---|---|---|
| Plain sound, 5 minutes held | 0.08 to 0.09 s | 0.11 to 0.19 s | 26 MB |
| MP4, 1080p at 5 Mbit/s, 98 s held | 0.13 to 0.14 s | 0.16 to 0.27 s | 6 MB |
| Matroska, the same film | 0.13 to 0.44 s | 0.19 to 0.50 s | 8 MB |
| HLS, the same film, one minute held at first | 6.5 s, waiting for more | 0.45 to 0.63 s | 32 MB |

libmpv's threads take more than one core for a tenth of a second. The film's bit rate changes the size of the copy, not
the work on its sound.

Nothing runs and nothing is kept while no sync is under way. The copy of the stream lies in `<data>/cache/sound` for
the fraction of a second it is read: at most 512 MB, removed however the sync ends, or by a later sync when the app
was ended meanwhile. The worker has no lower priority: it needs a fifth of a second of processor time while the video is
stopped, most of it inside libmpv's own threads, which would not take that priority over.

## Limits

- **Very large streams**: 4K at 25 Mbit/s fits only 60 to 80 seconds into the usual cache; that is mostly
  refused ("too little is said here"). A larger video cache in Settings helps.
- **A speed 0.1 % off** (24 against 23.976) does not show in minutes. The shift is right there and a second off a quarter
  of an hour later.
- **Another cut**: the shift is right for the part that was heard; after a cut, press again.
- Files at another speed are recognised and refused, not corrected.

## Why not lapse

[lapse](https://github.com/Schwponaco-org/lapse) 2.6.1 (GPL-3.0, C++) solves the same task well for files on disk,
and its method is the model for ours (see the head of `subtitle_sync`). It does not fit this app: it reads a whole
video file through its own FFmpeg, while this app plays network streams it holds minutes of; it uses up
to 8 threads; it is a 10.6 MB package with onnxruntime and the Visual C++ runtime that would have to be
shipped, sandboxed and updated on two systems. Ours adds one dependency without dependencies of its own
(`earshot`, 75 KB, MIT/Apache-2.0) and works on the samples in memory.
