# subtitle_sync

Finds how far a subtitle is off by comparing when its lines show with when people speak. Pure: samples
and line times go in, a verdict comes out; no files, no player, no threads. Where the sound comes
from and why it is built this way: `docs/SUBTITLE_SYNC.md`.

| Part | Responsibility |
|---|---|
| `Listener` → `Heard` | how much each 16 ms of mono 16 kHz sound is like a voice (`earshot`); ten minutes take 30 ms |
| `spoken_spans` | the lines that are spoken, tidy and in order; sounds, songs and credits are left out |
| `evidence` | how well the lines fit for one shift: do people talk while they show, does somebody start to talk when they start |
| `search` | the same for every shift up to 90 s either way, and how far the best stands out |
| `groups` | whether groups of lines, asked alone, want the same shift |
| `judge` → `Verdict` | a shift only when it is proven: enough lines, far above all others, and found again by the groups and by thirds of the sound alone. Otherwise the reason |

A speed 0.1 % off (24 against 23.976 pictures a second) does not show in minutes of sound: the shift is right
where it was found and off by a second a quarter of an hour later.

Test: `cargo test -p subtitle_sync`.
