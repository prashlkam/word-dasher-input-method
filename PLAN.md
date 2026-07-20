# Word-Dasher — Detailed Build Plan

A cross-platform (Windows / Linux / macOS) clone of the **Dasher** zooming text-entry
interface, written in **Rust**, with one key extension:

> After a letter is selected on the first level, the zooming canvas stops showing
> nested letters and instead shows **whole words** starting with that letter.
> Words are **ranked by how often the user has picked them** — most-used words
> appear highest (largest / easiest to steer into). Usage counts persist between
> sessions.

---

## 1. Background: how classic Dasher works (what we are cloning)

- The screen is a 2D canvas. Candidate symbols are stacked vertically on the
  right side as colored boxes; box **height is proportional to the symbol's
  probability**.
- The user steers a pointer (mouse, touch, eye-tracker, joystick). The world
  continuously **zooms toward the pointer**: boxes near the pointer's vertical
  position grow, everything flows leftward past a crosshair.
- When a box flows past the crosshair, its symbol is **committed** to the output
  text. Steering left of the crosshair zooms out / deletes (undo).
- Writing is therefore one continuous gesture — no discrete clicks needed.

### Our variant ("two-stage" Dasher)

| Stage | Canvas contents | Selection result |
|-------|-----------------|------------------|
| 1 — Letter stage | The alphabet `a–z` (plus space, punctuation) as boxes, sized by letter frequency | Selected letter is appended to the current word; canvas switches to Stage 2 |
| 2 — Word stage | Words from the lexicon whose prefix matches what's typed so far, **sorted by usage count (desc)**, box height ∝ rank weight. A special **"spell it" / letter row** is included so the user can add another letter (staying in Stage 2 with a longer prefix) or type a word not in the lexicon | Selected word replaces the partial word in the output buffer, a space is appended, its usage count is incremented and persisted, canvas resets to Stage 1 |

So single letters appear on the "first line" (initial canvas); once a letter is
chosen, the space below/after it is populated with ranked candidate words.

---

## 2. Technology choices

| Concern | Choice | Rationale |
|---------|--------|-----------|
| Language / toolchain | Rust stable, edition 2021, `cargo` workspace | Requirement |
| GUI / rendering | **`eframe` + `egui`** (winit + glow/wgpu underneath) | Truly cross-platform (Win/Linux/macOS from one codebase), immediate-mode painting is ideal for a canvas that redraws every frame at 60 fps, trivial input handling, no C dependencies |
| Persistence of usage counts & settings | **JSON via `serde` / `serde_json`** in the platform data dir | Human-readable, easy migration; word counts are small (tens of KB). Upgrade path to `sled`/SQLite only if ever needed |
| Platform data/config dirs | `directories` crate (`ProjectDirs`) | Correct per-OS paths: `%APPDATA%`, `~/.local/share`, `~/Library/Application Support` |
| Lexicon | Bundled word-frequency list (e.g. top ~50k English words with corpus frequencies, `include_str!`-embedded), stored in a **prefix trie** at runtime | Fast prefix queries for Stage 2; corpus frequency is the tie-breaker below user usage count |
| Error handling | `anyhow` (binary) + `thiserror` (library crates) | Standard practice |
| Logging | `log` + `env_logger` | Debugging the dynamics math |
| CI | GitHub Actions matrix (windows-latest, ubuntu-latest, macos-latest) | Proves cross-platform on every push |

Alternatives considered: `iced` (retained-mode, more ceremony for a custom
zooming canvas), `Slint` (licensing considerations), `Tauri` (webview — heavier,
and the core render loop is better native). `egui` is the pragmatic fit.

---

## 3. Workspace layout

```
word-dasher/
├── Cargo.toml                 # [workspace]
├── PLAN.md                    # this file
├── assets/
│   └── words_en.txt           # "word<TAB>corpus_freq" per line, embedded at build
├── crates/
│   ├── dasher-core/           # NO GUI deps — pure logic, fully unit-testable
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── model.rs       # probability model: letter freqs, word ranking
│   │       ├── trie.rs        # prefix trie over the lexicon
│   │       ├── layout.rs      # node -> interval [low, high) allocation
│   │       ├── dynamics.rs    # zoom/steer math, coordinate transforms
│   │       ├── state.rs       # editor state machine (Stage1/Stage2, buffer)
│   │       └── usage.rs       # usage-count store: load/save/increment/rank
│   └── dasher-app/            # the eframe binary
│       └── src/
│           ├── main.rs
│           ├── app.rs         # eframe::App impl, frame loop
│           ├── canvas.rs      # painting boxes, labels, crosshair
│           ├── input.rs       # mouse / keyboard / touch steering
│           └── settings_ui.rs # speed slider, pause, theme, clear-history
└── .github/workflows/ci.yml
```

The split matters: **all Dasher math and the ranking logic live in
`dasher-core` with zero GUI dependencies**, so the interesting behavior is
testable headlessly and the GUI crate stays thin.

---

## 4. Core design

### 4.1 Coordinate system & dynamics (`dynamics.rs`)

- Model space: the visible world is an interval of an (conceptually infinite)
  number line `[0, 1)`; every candidate node owns a sub-interval sized by its
  probability. Screen `y` maps linearly onto the visible interval; screen `x`
  encodes zoom depth (log scale, as in real Dasher).
- Each frame (`dt` from egui):
  1. Read pointer position → target point `(tx, ty)` in model space.
  2. Zoom the visible interval toward `ty` at a rate proportional to
     `speed * f(tx)` — pointer far right = fast zoom in, at crosshair = stop,
     left of crosshair = zoom out (which un-commits, i.e. backspace).
  3. Any node whose interval fully contains the visible interval past the
     crosshair threshold ⇒ **commit** that node (letter or word).
- Tunables in one `DynamicsParams` struct: max bits/sec (speed), nonlinearity,
  dead zone. Speed exposed as a UI slider.

### 4.2 Layout (`layout.rs`)

- `fn layout(children: &[Candidate]) -> Vec<(Candidate, Range<f64>)>`
  Splits the parent interval among children proportionally to weight, in
  display order, with a minimum box size clamp so low-ranked items remain
  hittable and a "…more" overflow node when candidates exceed a cap (e.g. 24
  words on screen; steering into "…more" reveals the next page).

### 4.3 State machine (`state.rs`)

```
enum Stage {
    Letters,                       // Stage 1: alphabet boxes
    Words { prefix: String },      // Stage 2: ranked words for `prefix`
}

struct Editor {
    output: String,     // committed text
    stage: Stage,
}
```

Transitions:
- `Letters` + commit(letter `c`) → `Words { prefix: c }`
- `Words{p}` + commit(word `w`) → append `w + " "` to output, `usage.record(w)`, → `Letters`
- `Words{p}` + commit(letter node `c`) → `Words { prefix: p + c }` (narrows the word list)
- `Words{p}` + commit(space with unknown word) → accept the raw prefix as a new word, **add it to the usage store** (so it's ranked next time), → `Letters`
- Zoom-out past a commit boundary → undo the corresponding transition (backspace semantics), including decrementing a just-recorded usage count.

### 4.4 Candidate generation & ranking (`model.rs`, `trie.rs`, `usage.rs`)

Stage 1 weights: static English letter unigram frequencies (bundled table).

Stage 2 candidates for prefix `p`:
1. `trie.words_with_prefix(p)` → `(word, corpus_freq)` list.
2. Score each word: `score = (usage_count(word), corpus_freq)` compared
   lexicographically — **user usage count dominates; corpus frequency breaks
   ties**; final tie-break alphabetical. This guarantees the requirement:
   *top-ranked (most-used) words appear higher/larger.*
3. Take top `N` (default 20), convert scores to box weights with additive
   smoothing: `weight = (usage + 1) * ln(1 + corpus_freq)` normalized — so a
   never-used word still gets a visible box, but a frequently used one is much
   larger and sits at the top of the column.
4. Append the letter-refinement row (small boxes for next letters that have
   matches) and the "accept prefix as-is" node.

### 4.5 Usage store (`usage.rs`)

- `HashMap<String, u32>` in memory.
- File: `<ProjectDirs data_dir>/usage.json`, e.g.
  `~/.local/share/word-dasher/usage.json` on Linux.
- Load at startup (missing/corrupt file ⇒ start empty, log a warning; never
  crash). Save debounced (2 s after last change) **and** on exit via
  `eframe::App::on_exit` — atomic write (write temp file, rename).
- Settings UI gets a "Reset word history" button.

---

## 5. Milestones

Each milestone compiles, runs on all three OSes, and has tests.

### M0 — Scaffolding (½ day)
- `cargo new` workspace, two crates, CI workflow with `cargo build`,
  `cargo test`, `cargo clippy -- -D warnings`, `cargo fmt --check` on the
  3-OS matrix. Blank eframe window opens.
- **Done when:** CI is green on all three platforms.

### M1 — Lexicon & ranking core (1 day)
- Embed word list, build trie, implement `words_with_prefix`, usage store with
  load/save/increment, the scoring function from §4.4.
- Unit tests: prefix queries, ranking order (used > unused, count ordering,
  corpus tie-break), round-trip persistence, corrupt-file recovery.
- **Done when:** `cargo test -p dasher-core` covers ranking exhaustively.

### M2 — Static canvas (1 day)
- Render Stage 1: alphabet boxes stacked vertically, heights ∝ letter
  frequency, labels, crosshair. Click-to-select as a temporary input (proves
  layout before dynamics exist).
- **Done when:** clicking letters/words drives the full state machine and the
  output text line updates, on all platforms.

### M3 — Zooming dynamics (2–3 days, the hard part)
- Implement §4.1: continuous zoom toward pointer, commit on crossing the
  crosshair, zoom-out = undo. `egui::Context::request_repaint()` every frame;
  frame-rate-independent integration using real `dt`.
- Smooth interpolation of box rectangles; speed slider; Space/click toggles
  pause (essential for a steering UI).
- Headless tests: scripted pointer trajectories against the dynamics module
  asserting the expected commit sequence.
- **Done when:** you can write "hello world" hands-on-mouse without clicking.

### M4 — Two-stage word feature (1–2 days)
- Wire Stage 2 into the canvas: after a letter commits, the zooming world is
  rebuilt from ranked word candidates; word boxes show the full word text;
  committing a word emits it + space, bumps its count, saves, resets to
  Stage 1. Letter-refinement and unknown-word paths from §4.3.
- Integration test at the state-machine level: select "t" → see "the" ranked
  first after using it twice, etc.
- **Done when:** repeated use visibly re-ranks words between and within
  sessions.

### M5 — Editing & polish (1–2 days)
- Undo/backspace via zoom-out fully consistent (including usage decrement).
- Copy-to-clipboard button (`arboard` or egui's clipboard), clear buffer,
  dark/light theme, font scaling, color scheme distinguishing letters vs words
  vs the used/unused gradient.
- Keyboard fallback steering (arrow keys) for accessibility parity.

### M6 — Packaging & release (1 day)
- `cargo dist` (or a release workflow) producing: Windows `.exe` (+ optional
  MSI), macOS universal `.app`/dmg (unsigned initially), Linux binary +
  `.desktop` file / AppImage.
- App icon, `--version`/`--help`, README with GIF demo.
- Manual smoke-test checklist per OS (window opens, HiDPI scaling, data dir
  correct, counts persist across restart).

**Total estimate: ~7–10 working days.**

---

## 6. Testing strategy

| Layer | How |
|-------|-----|
| Trie / ranking / usage store | Plain unit tests in `dasher-core` (no GUI) |
| Dynamics | Deterministic simulation tests: feed synthetic pointer paths + fixed `dt`, assert commit sequences and undo behavior |
| State machine | Table-driven transition tests incl. unknown words and undo-with-decrement |
| Persistence | Temp-dir round trips, atomic-write crash simulation, corrupt JSON recovery |
| GUI | Kept thin deliberately; manual checklist per platform + CI compile on all three OSes |

---

## 7. Risks & mitigations

1. **Dynamics feel wrong** (too twitchy / too slow) — highest risk. Mitigate:
   isolate all constants in `DynamicsParams`, add an on-screen debug overlay
   (zoom rate, fps), tune early in M3 rather than after.
2. **Too many word boxes to render/steer** — cap at N with "…more" paging and
   a minimum box height (§4.2).
3. **Unknown words unreachable** — the letter-refinement + accept-prefix nodes
   in Stage 2 guarantee any string remains typeable.
4. **macOS/Windows quirks without hardware** — CI compiles everywhere from day
   one; eframe abstracts windowing; keep GUI code minimal.
5. **Usage file corruption** — atomic writes + tolerant loader.

---

## 8. Stretch goals (explicitly out of scope for v1)

- Multi-word / n-gram prediction (predict the *next* word after a commit).
- Language model interpolation (PPM like real Dasher, or a small on-device LM).
- Eye-tracker / gamepad input backends.
- Multiple languages / user-imported lexicons.
- IME-style integration to type into other applications (very platform-specific;
  v1 is a standalone window with copy-to-clipboard).
