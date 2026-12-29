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

A stream in pieces (HLS, DASH) is held only a minute ahead. While the answer is not proven the player
reads on, up to five minutes, inside the viewer's cache limits, also while paused. Where the cache's size or the
host ends that sooner (10 s of new sound are enough), what came in is compared before the video goes on.

## When it counts as proven

`subtitle_sync::judge` compares every shift up to 90 s either way at five speeds: the file's own, and files made for
25 pictures a second beside a film of 24 or 23.976, and the other way round. It answers with a shift and a
speed only when all of these hold; the numbers are at the top of `verdict.rs`:

- the best shift stands out by 12 (its deviations above the middle of all others plus those above the next best), and by
  half a step more for each line fewer than 20; fewer than 8 lines prove nothing;
- three quarters of the groups of lines have nothing against it: none of the others fits clearly better elsewhere;
- its speed is ahead of every other: by 3, and by 6 with at least 40 lines when the file has to be stretched.

Doubt means refusing. "Does not fit" is said only after 60 lines with next to nothing found; everything between is "not yet".

## What the viewer gets

Subtitles panel → "Automatic sync" (key Y), or the button in the Timing panel.

1. The video stops for 15 s at the most and the panel says that it listens (Cancel or Esc ends it). Mostly the answer is there
   at once, or as soon as the player has read a few minutes ahead.
2. When nothing is proven by then the video goes on, and every new minute is compared together with
   all before it. "Syncing subtitles…" stands at the top with the player's controls, the panel has "Stop syncing", and a pop-up
   tells the end. That is an answer, "does not belong to this video", or no sure match after 25 looks.

Its answer is the ordinary subtitle delay: the steps, Reset and "stays for another source, gone with the next video" work
on it as before. A speed belongs to the file it was found for. When another source shows the same file it stays; as soon as
another subtitle shows, by the viewer's choice or the player's (another source, a preferred language that comes late), it
goes and the shift with it. A plain shift stays, as before.

A step by hand, another subtitle, source or video ends a sync, and its late answer is dropped (one number per sync,
`app_services/src/subtitle_timing.rs`).

Not offered, with the reason in the panel: subtitles inside the video (the app has no file with their times). Refused: live
channels.

## How often it is right

Measured on real films with separate subtitle files that were shifted on purpose: public domain films of 78 to 113 minutes
with English speech and their Arabic and English files, heard through the real player. Three films were used to improve
the method; three were held back and measured twice only, before any change and with the finished rule. What is right was taken from another
source: Windows' own speech recogniser finds single English lines in the sound. It showed that the files themselves wander by up
to half a second from scene to scene; that slow error is taken out of what counts as right, for every film and in both columns below.

**The three held-back films**, 17 shifts of up to a minute either way, "before" being the first version of this feature.
Right is within 200 ms (in the middle 10 ms off):

| Sound heard | Arabic: refused before | now | English: refused before | now | Wrong |
|---|---|---|---|---|---|
| 1 minute | 74 % | 70 % | 72 % | 68 % | 0 |
| 2 minutes | 36 % | 27 % | 32 % | 23 % | 0 |
| 3 minutes | 22 % | 15 % | 19 % | 11 % | 0 |
| 5 minutes | 4 % | 2 % | 2 % | 0 % | 0 |

At one place of one Arabic file the answer was 0.4 s off, before and now (17 of the 2 074 tries with 2 minutes; the test counts
them apart as "a little off"). It is the right place in the film; the recogniser says that the lines of that scene are early themselves.

**Going on while watching**, pressed at every other minute of these films, one more minute at a time:

| | within 2 min | 3 min | 5 min | 7 min | 15 min | Wrong |
|---|---|---|---|---|---|---|
| Its own Arabic file (123 tries) | 72 % | 86 % | 97 % | 98 % | 98 % | 0 |
| Its own English file (123) | 77 % | 90 % | 99 % | 99 % | 99 % | 0 |
| Made for another speed (492) | 0 | 0 | 0 | 26 % | 90 % | 0 |
| A scene cut out (246) | 46 % | 56 % | 82 % | 91 % | 95 % | 0 |
| Another film's file (2 460) | | | | | | 0; "does not belong" for 92 % |

The films used for improving give 94 % after 7 minutes. What stays open are mostly the last minutes of a film, where too
little is said. Shifts of one stretch share its sound, so these are far fewer independent cases than tries: 6 films, 263 places.

What chance can do sets the limits. In 21 000 tries, each film with every other file and with its own at other places, going on
for up to 25 minutes, the nearest stayed 1.9 below what is asked; each step of one is reached by about four in ten. A
limit 1.5 lower had let another film's file through at one place, in the real player. So a wrong move is not impossible,
only very rare: carried on from these figures, about one in 100 000 tries with a file that does not belong.

Also tried, in a simulation on the three films of the improvement (23 500 tries), without a wrong place:

| Its own Arabic file, with | within 5 min | 10 min | 15 min |
|---|---|---|---|
| nothing added | 90 % | 94 % | 94 % |
| noise mixed in, half as loud | 90 % | 94 % | 94 % |
| music mixed in, 0.7 times as loud | 89 % | 94 % | 94 % |
| other people's talk mixed in, half as loud | 67 % | 89 % | 90 % |
| the habits of translators: lines joined, split or left on screen, credits, sounds without brackets | 78 % | 93 % | 94 % |
| long silence, or a file that ends early | 67 % | 75 % | 77 % |
| a viewer who jumps about | 56 % | 83 % | 89 % |

Two more films had been set aside before any result was seen, because the recogniser showed that their files do not keep one distance
to the film. In one it wanders by 0.8 s: 89 of 95 places got an answer and none contradicts the recogniser. The other file is for another
cut and jumps by up to 8 s from scene to scene: no place got an answer, as no single shift can mend it.

Texts in UTF-8, UTF-16 and Windows-1256, with marks for right to left, keep all their lines; only the times and "is this
spoken" are used.

**Not measured**: films with Arabic or any other speech than English, and modern sound mixes.

To measure other films: put `<film>.mp4` and `<film>.<language>.srt` (in time) into a folder and run

`CS_SYNC_FILMS=<folder> CS_LIBMPV_PATH=<libmpv> cargo test --release -p app_shell --test t4_sync_accuracy -- --ignored --nocapture`

It listens through the real player, prints both tables and fails on one wrong answer.

## What it costs

A sync with the real libmpv, video stopped, four shifts each, three runs (Ryzen 7 7800X3D, test build; the player's own
share is included):

| Stream | Time to the answer | Processor time | Extra memory at the most |
|---|---|---|---|
| Plain sound, 5 minutes held | 0.08 to 0.11 s | 0.09 to 0.20 s | 15 MB |
| MP4, 1080p at 5 Mbit/s, 98 s held | 0.16 to 0.18 s | 0.17 to 0.33 s | 7 MB |
| Matroska, the same film | 0.16 to 0.18 s | 0.22 to 0.39 s | 7 MB |
| HLS, the same film, one minute held at first | 2.0 s, most of it waiting for more | 0.39 to 0.55 s | 31 MB |

While the film is watched there is one look a minute, and only the new minute is copied. Comparing takes 6 ms after one minute of
sound, 20 ms after ten and 48 ms after 25; between the looks the player is asked five times a second how much it holds.

libmpv's threads take more than one core for a tenth of a second. The film's bit rate changes the size of the copy, not
the work on its sound.

Nothing runs and nothing is kept while no sync is under way. The copy of the stream lies in `<data>/cache/sound` for
the fraction of a second it is read: at most 512 MB, removed however the sync ends, or by a later sync when the app
was ended meanwhile. The worker has no lower priority: it needs a fifth of a second of processor time while the video is
stopped, most of it inside libmpv's own threads, which would not take that priority over.

## Limits

- **Very large streams**: 4K at 25 Mbit/s fits only 60 to 80 seconds into the usual cache, so the answer
  mostly comes while watching. A larger video cache in Settings makes it quicker.
- **A speed 0.1 % off** (24 against 23.976) does not show in minutes. The shift is right there and a second off a quarter
  of an hour later.
- **Another cut**: the shift is right for the part that was heard; after a cut, press again.
- **A file for another speed** takes ten minutes of watching and more: 25/24 and 25/23.976 differ by a thousandth, and until the
  right one is certain nothing is changed.
- **The last minutes of a film** and scenes with hardly any talk may end without an answer.

## Why not lapse

[lapse](https://github.com/Schwponaco-org/lapse) 2.6.1 (GPL-3.0, C++) solves the same task well for files on disk,
and its method is the model for ours (see the head of `subtitle_sync`). It does not fit this app: it reads a whole
video file through its own FFmpeg, while this app plays network streams it holds minutes of; it uses up
to 8 threads; it is a 10.6 MB package with onnxruntime and the Visual C++ runtime that would have to be
shipped, sandboxed and updated on two systems. Ours adds one dependency without dependencies of its own
(`earshot`, 75 KB, MIT/Apache-2.0) and works on the samples in memory.
