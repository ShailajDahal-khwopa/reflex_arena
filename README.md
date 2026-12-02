# Reflex Arena
Game to be used in it circle khce.
A small ggez game: reaction test -check> typing test -> memory test, with a SQLite leaderboard.

## Run
Build the project yourself using:
```
cargo run --release                      # the game
cargo run --release --bin sentence_manager   # terminal tool to edit typing sentences
```

### Prebuilt Linux and Windows binaries

Every push to GitHub builds both programs for Linux x64 and Windows x64. To download
them, open the successful **Build (Linux and Windows)** run in the repository's
Actions tab and download the matching artifact:

- `reflex-arena-linux-x64`: contains `reflex_arena` and `sentence_manager`
- `reflex-arena-windows-x64`: contains `reflex_arena.exe` and `sentence_manager.exe`

Push a version tag such as `v1.0.0` to also publish both packages on the GitHub
Releases page, after both platform builds succeed:

```
git tag v1.0.0
git push origin v1.0.0
```

Each package includes this README. To build locally on Windows, run
`cargo build --release --locked --bins`; the executables are in `target\release`.

Both programs share one SQLite file, `reflex_arena.db`, created in the folder you run
them from (set `REFLEX_ARENA_DB=/path/to/file.db` to change it). It holds two tables:
`sentences` (typing test) and `scores` (leaderboard, including per-game stats).
`rusqlite` is built with the `bundled` feature, so you only need a C compiler, not SQLite.

## Flow

1. Type your name, press **Enter**.
2. **Reaction**, 3 rounds: press any key/click to arm, screen turns **green**, wait 2-4 s,
   screen turns **red**, press any key. Pressing during green restarts that round.
3. **Typing**: type a random sentence from the database. Timer starts on the first keystroke.
4. **Memory**: a random 12-character code is shown for 10 s, then hidden. Type it back
   (case sensitive) and press **Enter**.
5. Results screen with total points, per-game stats and your leaderboard position.
   **Enter** returns to the name screen. **Esc** quits at any time.

The top-10 leaderboard is always drawn in the top-right corner.
Click the theme button in the top-left corner to switch between light and dark themes.

## Scoring (src/scoring.rs)

Each game is scored 0-100 and the total is the average of the three, so every game is
worth one third. Each curve is anchored so a typical result lands on exactly 50:

| Game     | Formula                                   | 50 points at | Examples                                  |
|----------|-------------------------------------------|--------------|-------------------------------------------|
| Reaction | `100 / (1 + (avg_ms / 280)^4)`            | 280 ms       | 150 ms -> 92, 200 -> 79, 400 -> 19        |
| Typing   | `100 / (1 + (40 / net_wpm)^2)`            | 40 WPM       | 20 WPM -> 20, 80 -> 80, 120 -> 90         |
| Memory   | `100 * (12 - edit_distance) / 12`         | 6 of 12 chars| 12/12 -> 100, 0/12 -> 0                   |

Net WPM counts only correct characters (`correct / 5 / minutes`). The memory score uses
edit distance, so a single missed character doesn't shift and ruin everything after it.

The actual average values are yet to be calibrated and may be subject to change when further data is collected.

## Notes

- The memory alphabet leaves out look-alike characters (`I O l 0 1`) so results measure
  memory rather than font squinting. Edit `PW_CHARS` in `main.rs` to change that.
- Sentence manager rules: 20-200 characters, plain ASCII only (so everything is typable),
  no duplicates. It can list, add, edit, delete, search, and bulk-import a text file.
- The default font is monospaced, and all text is placed on a fixed character grid, which
  is what keeps the typing test cursor perfectly aligned.
