# Word Dasher

A cross-platform (Windows / Linux / macOS) clone of the classic
[Dasher](https://en.wikipedia.org/wiki/Dasher_(software)) zooming text-entry
interface, written in Rust with `egui`/`eframe` — plus a twist:

- **Stage 1 — letters:** the canvas shows the alphabet as boxes sized by
  letter frequency. Steer into a letter to select it.
- **Stage 2 — words:** once a letter is selected, the canvas shows **whole
  words** starting with that prefix, **ranked by how often you have used
  them** — your most-used words get the biggest boxes at the top. A
  letter-refinement row lets you narrow the prefix or spell words the
  lexicon doesn't know, and **✓ accept** commits the raw prefix as a new
  word (which then joins the ranking).

Usage counts persist between sessions (`usage.json` in the platform data
directory), so the app keeps adapting to your vocabulary.

## Controls

| Input | Action |
|---|---|
| Move mouse right of the crosshair line | Zoom toward what's under the pointer (selects it) |
| Move mouse left of the crosshair | Zoom out / undo the last selection |
| Click a box | Select it directly |
| `Space` | Pause / resume the zooming world |
| `Backspace` | Undo |
| Arrow keys | Steer with the keyboard instead of the mouse |

The speed slider in the toolbar controls how fast the world zooms.

## Building & running

Requires a stable Rust toolchain (<https://rustup.rs>). Then:

```sh
cargo run --release -p dasher-app
```

The same command works on Windows, Linux and macOS; CI builds and tests all
three on every push.

## Layout

- `crates/dasher-core` — GUI-free logic: lexicon trie, ranking model,
  interval layout, zooming dynamics, editor state machine, persistent usage
  store. All behavior is unit-tested here (`cargo test -p dasher-core`).
- `crates/dasher-app` — the thin `eframe` shell: canvas painting, input,
  settings UI.
- `assets/words_en.txt` — the bundled `word<TAB>frequency` lexicon, embedded
  at build time. Replace or extend it freely.

See [PLAN.md](PLAN.md) for the full design document.
