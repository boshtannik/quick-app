# Quick UI — log

## 2026-12-22 — project setup and decisions

- Project location: `/home/jack/w/quick_ui`, separate from
  `/home/jack/w/slint-sailfish`.
- Reused the existing standalone Slint backend architecture:
  SDL2 host + OpenGL/GLES + FemtoVG GPU renderer + Maliit D-Bus bridge.
  Path dependencies point at `../slint-sailfish/slint`.
- Decided to keep Slint as the drawing engine, but use **no `std-widgets`** and
  no image assets. The new UI library is `ui/lib/quick_ui.slint`, built only
  from Slint primitives (`Rectangle`, `Text`, `TextInput`, `TouchArea`,
  `Flickable`).
- Interaction model is swipe-only, implemented as a full-screen `TouchArea`
  overlay that classifies a completed drag by dominant axis:
  up/down selects previous/next, right activates/increases, left
  cancels/decreases. Threshold starts at 24 logical px.
- Default palette is monochrome black/white with configurable theme colors.
  Selected rows invert; text/number inputs intentionally stay non-inverted
  (left marker + border indicates selection).
- Sound files are generated procedurally by `tools/generate_sounds.py` into
  `assets/sounds/*.wav`: `select.wav` (660 Hz, 45 ms), `good_action.wav`
  (880 Hz, 70 ms), `bad_action.wav` (587 Hz, 70 ms), `error.wav`
  (2 × 392 Hz, 70 ms, 60 ms gap), all stereo 16-bit 44.1 kHz with short
  attack/release envelopes to avoid clicks.
  The backend embeds the WAVs with `include_bytes!` and plays them through
  SDL audio (`SDL_OpenAudioDevice` + `SDL_QueueAudio`).
- Declarative files use `.qui`, line-based, no curly braces. Top-level
  `include`, `root`, `menu`; indented item lines; indented `include` includes a
  reusable fragment. Example files created under `ui/screens/main.qui`,
  `ui/screens/parts/controls.qui`, and `ui/menus/about.qui`.
- Build pipeline: `build.rs` calls `quick-ui-compiler::compile_file`, validates
  the declarations, writes generated Slint into `OUT_DIR`, then
  `slint_build::compile_with_config` generates Rust bindings included via
  `slint::include_modules!()`.
- Open items for later user testing: exact slider/value gesture behavior,
  text-input editing gestures, sound pitches/durations, and whether selection
  should include labels.

## 2026-12-22 — first working slice

- Implemented `quick-ui-compiler` (`crates/quick-ui-compiler`): line parser,
  validation diagnostics with file/line, top-level and in-menu fragment
  includes, cycle detection, unique ids, slider/number validation, and Slint
  code generation. Unit tests cover include/reuse parsing, invalid slider
  bounds, duplicate ids, and include cycles (3 tests pass).
- Implemented `ui/lib/quick_ui.slint`: `QuickUiHeader`, `QuickUiLabel`,
  `QuickUiAction`, `QuickUiToggle`, `QuickUiSlider`, and `QuickUiInput`
  (single-line, multi-line, numeric via `TextInput`). No `std-widgets`, no
  images. Selected rows invert except text/number inputs.
- Generated `QuickUiWindow` exposes theme colors, `active-menu`, per-item typed
  properties/callbacks, `cancelled()`, and `play_sound(kind)`.
- Added sample declarations:
  - `ui/screens/main.qui` includes `ui/menus/about.qui` and fragment
    `ui/screens/parts/controls.qui`.
  - Demonstrates multi-menu switching (`About` → `Back`), invert theme toggle,
    slider, single-line input, multi-line textarea, and number input.
- Added procedural WAV generator `tools/generate_sounds.py` and generated
  `assets/sounds/{select,good_action,bad_action,error}.wav` (stereo 16-bit
  44.1 kHz). Backend embeds them and plays through SDL audio; added backend
  audio parse unit test (total 12 backend tests).
- Connected `src/main.rs` callbacks: sound playback, theme inversion, menu
  switching, Quit.
- Verified with an offscreen probe before removing it:
  - swipe down selected next row and emitted `select`;
  - swipe right on slider changed 50 → 55 with `good`;
  - swipe left changed 55 → 50 with `bad`;
  - swipe right on toggle flipped it; swipe left emitted `cancelled` + `bad`;
  - rendered 480×800 black/white menu snapshot looked correct.
- `./do check` passes (12 backend tests + 3 compiler tests + workspace check)
  and `./do rpm build` produces `quick-ui-0.1.0-1.aarch64.rpm` without
  warnings. Not yet deployed to a device.

## 2026-12-22 — feedback pass: typed enums, submenus, keyboard, fixes

- Replaced raw sound action strings with enums:
  - generated Slint enum `QuickUiSound { select, good, bad, error }` and
    typed `play-sound(sound: QuickUiSound)` callback;
  - backend `Sound { Select, GoodAction, BadAction, Error }` enum; `play_sound`
    now takes `Sound`.
- Added named `QuickUiMetrics` constants in the UI library and named default
  constants in the compiler; removed magic numbers from the touched code.
- Menu title sections now support `title <id> "text"` (alias of header) and are
  right-aligned; normal items stay left-aligned.
- Added submenu support in `.qui` (`action <id> "label" to=<target>`), validated
  at compile time (`unknown menu` errors). Action rows with a target draw a dot
  at the right end.
- Added `can-go-back` root property and upper-left back dot; `menu-requested`
  callback with a Rust navigation stack in `src/main.rs`; cancel/left swipe on a
  submenu pops back to the previous menu.
- Added PC keyboard navigation: `FocusScope` handles Up/Down (select), Right
  (activate), Left (cancel); tested offscreen with `WindowEvent::KeyPressed`.
- Hold+drag selection: swipe layer now tracks drag steps of `swipe-step` and
  calls `select-by(delta)` so one continuous drag can move several items;
  verified 5 steps in one move event.
- Slider progress fill fixed: separate dim track and full-opacity fill
  rectangles; verified 70% and 80% bars render visibly in the snapshot.
- Text/number inputs: `focus-input()` now sets selection offsets at end of text
  (clamped by Slint) so cursor starts at the end; numeric input sends
  `QT_IMH_DIGITS_ONLY` and disables prediction/autocapitalization in Maliit
  hints so Sailfish should open the number keyboard.
- Added `ui/menus/playground.qui` with Playground and nested Advanced submenus,
  included above About in `ui/screens/main.qui`, with toggles, sliders, text,
  textarea, number inputs, and nested submenu action.
- Created `TODO.md` with all requests and remaining architecture work; the
  biggest pending item is removing Slint entirely and building our own clean
  framework (no Slint, no third-party UI dependencies). Current docs state this
  honestly; they must be rewritten after the migration.

Verification after this pass: offscreen probe verified keyboard arrows,
hold-drag selection, submenu request, slider fill, back dot, and title
alignment. `./do check` passes (12 backend tests + 4 compiler tests +
workspace check), and warning-free aarch64 `./do rpm build` produces
`quick-ui-0.1.0-1.aarch64.rpm`. Phone verification of numeric keyboard hints,
cursor-at-end, dots/navigation, and audio is still pending.

## 2026-12-22 — submenu polish, slider edit mode, choices, sound config

- Removed/kept no "Back" action buttons; submenus are exited with bad/left
  swipe via the navigation stack.
- Hold+drag navigation now supports reversing direction without lifting the
  finger: signed drag steps are compared against the last step count, so
  dragging back up navigates back the same number of items.
- Slider edit mode: good/right opens the slider (back dot shown); hold+drag
  up/down or keyboard Up/Down changes the value by `step`; bad/left exits edit
  mode without changing menu selection.
- Input/textarea style: `style=underlined` (default) draws only a bottom line;
  `style=bordered` keeps the box border. Sample uses underlined for name/bio
  and bordered for notes/token.
- Sound configuration: added `SoundConfig { enabled, volume }` to
  `RuntimeOptions` passed at initialization; runtime `set_sound_enabled` and
  `set_sound_volume`; Playground sound toggle and volume slider are wired to
  those APIs.
- Added `choice` and `multi` components in `.qui`:
  - `choice` opens a chooser overlay with single selection, dot marking the
    current option, right confirms, left cancels;
  - `multi` opens a chooser of toggles, right toggles the highlighted option,
    left closes; validates options/values at compile time.
- Updated Playground with Difficulty (choice), Features (multi), sound controls,
  and Advanced submenu; added input-style and chooser compiler tests.
- Verified offscreen: slider edit 50→40 via up-drag then reverse down-drag back
  to 50 without lifting; right/left/menu actions; choice selection value 2;
  multi option toggled; underline/bordered rendering and playground snapshot.
- `./do check` passes (13 backend tests + 5 compiler tests) and warning-free
  aarch64 `./do rpm build` produces `quick-ui-0.1.0-1.aarch64.rpm`. Phone
  verification still pending for these latest changes.

## 2026-12-22 — typed choice/multi model, slider overlay, vibration, style none

- Choice/multi now generate a typed Rust model file (`OUT_DIR/quick_ui_model.rs`,
  included by `src/main.rs`): enums with `from_value`/`as_value`/`label`/`INITIAL`
  for choice, bool-field structs with `from_flags`/`flags`/`OPTION_LABELS` for
  multi. `src/main.rs` uses these types for callbacks and app state.
- Choice/multi rows display their current selected value text on the right side
  before the submenu dot. Multi values join selected option labels with commas.
- Slider edit mode now renders an overlay with only the active slider (leaving
  the back dot above it); swipe/keyboard Up increases, Down decreases; bad/left
  exits. Returning from submenus preserves per-menu selected positions via
  `menu-selected-<menu>` root properties.
- Added `style=none` for inputs/textarea; default remains `underlined` for both
  single- and multi-line; sample about/controls show underlined, bordered, and
  none.
- Added vibration framework support:
  - `VibrationStrength { Weak, Normal, Strong }`,
    `VibrationConfig { enabled, strength }` in `RuntimeOptions`;
  - Sailfish ngfd D-Bus feedback (`feedback_press_weak` / `feedback_press` /
    `feedback_press_strong`) with runtime `set_vibration_enabled`,
    `set_vibration_strength`, `vibrate()`;
  - `vibrate()` fires alongside sound events when enabled.
- Playground Features multi = "Sound effects,Vibration,Turbo mode", wired to
  real sound/vibration toggles; Vibro strength choice mapped to backend config;
  Difficulty choice updates typed Rust state.
- Offscreen probe verified: slider up/down direction and reverse-drag, slider
  edit overlay isolation, selected-row persistence across menu switches, and
  typed `Difficulty::from_value` callback.
- `./do check` passes (13 backend tests + 5 compiler tests) and warning-free
  aarch64 `./do rpm build` produces `quick-ui-0.1.0-1.aarch64.rpm`. Vibration
  and phone-specific behavior still need device verification.

## 2026-12-22 — multi summary text

- Multi rows now display `<selected>/<total>` (for example `2/3`) on the right
  side just before the submenu dot, replacing the joined option labels. The
  chooser overlay still shows each option toggle. `./do check` passes (13
  backend + 5 compiler tests) and warning-free aarch64 RPM build passes.

## 2026-12-22 — D-Bus vibration fix, max-length, numeric keyboard, default style

- Found why vibration did not appear: ngfd listens on the **system bus** as
  `com.nokia.NonGraphicFeedback1.Backend` with interface
  `com.nokia.NonGraphicFeedback1` (method `Play(s event, a(sv) properties) -> u`).
  Verified directly via `gdbus call --system ...` for
  `feedback_press_weak`, `feedback_press`, `feedback_press_strong` (event ids
  1089/1090/1091 returned). Backend `feedback.rs` now uses the system bus,
  correct destination/interface, and `Vec<(String, Value)>` properties.
- Added input/textarea/number `max-length=<positive int>` (default 128):
  compiler validates positive values and initial text length; generated
  `limit-text` root callback + `install_quick_ui_hooks(&ui)` in
  `quick_ui_model.rs` truncates by Unicode chars on edit. Sample fields set
  limits (name 24, notes 180, age 3, etc.). Verified typing 40 chars into
  name yields 24.
- Numeric keyboard: backend now sends both Qt hints
  `ImhDigitsOnly | ImhPreferNumbers` and Maliit `contentType = 1`
  (`NumberContentType`), with prediction/autocapitalization disabled.
- Main menu notes (multiline) now uses default underlined style (removed sample
  `style=bordered`); bordered remains available via style param (Callsign in
  Advanced) and none via Token.
- `./do check` passes (13 backend tests + 6 compiler tests) and warning-free
  aarch64 `./do rpm build` produces `quick-ui-0.1.0-1.aarch64.rpm`.

## 2026-12-22 — phone vibration confirmed

- Sent weak/normal/strong test pulses via the ngfd system bus using
  `feedback_press` with `haptic.effect` overrides:
  - Weak: `touch_weak` (10 ms)
  - Normal: `short` (33 ms)
  - Strong: `strong` (66 ms)
- User confirmed all pulses are felt and the named strength levels can be
  relied on. (Earlier 10/20/30 ms events were too similar to distinguish.)

## 2026-12-22 — multi summary fix and playground cleanup

- Fixed multi value text: the count expression now sums both booleans in
  parentheses before string conversion, so it shows `2/2` instead of
  `110/2`.
- Removed placeholder Playground items without real behavior: `Difficulty`
  choice and `Turbo mode` (both the multi option and separate toggle).
  Playground Features multi is now `Sound effects,Vibration` (both wired to
  backend config), plus Vibro strength, volume, inputs, and Advanced submenu.

## 2026-12-22 — Sailfish app icon

- Added a Sailfish-style launcher icon using the official Sailfish base shape
  (circle + bottom-right square corner / single-shape4 path, 0.3 px safe
  padding) with white "Qui" text on black. SVG source at
  `assets/icons/quick-ui.svg`; PNGs generated at the four Sailfish hicolor sizes
  (86, 108, 128, 172) under `assets/icons/hicolor/<size>/apps/quick-ui.png`.
- Updated `quick-ui.desktop` to `Icon=quick-ui` and taught xtask RPM packaging
  to install all four icon sizes under `/usr/share/icons/hicolor/` (using
  `install -D` to create target directories). Verified the built RPM contains
  all four icon paths.

## 2026-12-22 — Qui example v0.2.0 release prep

- Renamed the sample application display name to "Qui example" (`template.toml`,
  desktop file, window title, xtask fallback) and bumped the app/RPM version to
  `0.2.0`.
- Embedded the app icon in the binary (BMP via `include_bytes!`) and set it as
  the SDL window icon; RPM continues to install all four Sailfish hicolor PNGs.
- Expanded README with "Who is it for?", complete `.qui` language reference,
  plug-and-go commands, theme/sound/vibration notes and updated layout.
- Built `quick-ui-0.2.0-1.aarch64.rpm` + SRPM; `./do check` passes (13 backend +
  6 compiler tests). Preparing GitHub release v0.2.0 and removing v0.1.0.

## 2026-12-22 — selected-only input styling and build cache

- Input/textarea border/underline is now hidden while unselected and shown only
  when selected (underlined/bordered styles; none shows neither).
- Explicitly enabled incremental builds in `.cargo/config.toml`; build caches
  (`.target-xtask` / `target`) are kept between runs instead of being cleaned.

- Fixed selected input styling visibility: text/number inputs are intentionally
  not inverted, so their selected indicator, border and underline now use the
  normal foreground color instead of the (invisible on black) selected text
  color.

- Updated sample `.qui` inputs in Main, Playground and Advanced to explicitly
  use `style=underlined` (number inputs remain underlined by default).

- Added `invert-on-selected=true|false` for `input`, `textarea`, and `number`
  (underscore alias `invert_on_selected` accepted). When true, the selected
  field inverts background/text like other rows. Sample `.qui` fields now use
  `style=none invert-on-selected=true` so selected inputs invert cleanly with
  no border or underline.

## 2026-12-22 — $version substitution and v0.3.0 release

- Added `$version` string substitution in the `.qui` compiler, populated from
  `CARGO_PKG_VERSION` in `build.rs`; About now shows `Version 0.3.0` via
  `label about_version "Version $version"`.
- Bumped app/RPM version to `0.3.0`; README documents `$version`.
- Built `quick-ui-0.3.0-1.aarch64.rpm` + SRPM; prepared new release and removed
  v0.2.0.

## 2026-12-22 — progress, time, date, color pickers and typed helpers

- Added `progress <id> "label" min= max= value= [unit=]` display component
  (`QuickUiProgress`), set from Rust with `<id>_value`.
- Added focused picker components with the same swipe/hold-drag UX as sliders:
  - `time <id> "label" value="HH:MM"` (cycles hour/minute);
  - `date <id> "label" value="YYYY-MM-DD"` (cycles year/month/day, clamps day to
    month length including leap years);
  - `color <id> "label" value="#RRGGBB"` (cycles R/G/B with color swatch).
  Right/good switches active segment, Left/bad closes, Up/Down or hold+drag
  changes the active segment.
- Added generated Rust helper value structs and `impl QuickUiWindow` convenience
  methods: `TimeValue`, `DateValue`, `ColorValue`, plus `set_<id>_choice`,
  `set_<id>_flags`, `set_<id>_time`, `set_<id>_date`, `set_<id>_color` and
  matching getters.
- Added progress/time/date/color examples in Playground and compiler tests for
  parsing/validation. Verified offscreen editing: alarm 07:30 -> 08:29,
  birthday 1990-06-15 -> 1991-05-16, accent color 58,123,213 -> 59,124,212,
  battery progress 42.5.

## 2026-12-22 — v0.4.0 release

- Added progress, time, date and color picker components plus typed Rust
  helper structs/methods for easy value setting.
- Color rows show a larger swatch dot at the right instead of RGB text.
- Bumped app/RPM version to 0.4.0; rebuilt and published release v0.4.0.

- Default volume lowered to 30%: SoundConfig volume 0.3, Main Volume slider
  value=30, Playground Sound volume slider value=30.

## 2026-12-22 — v0.4.1 release

- Default volume set to 30% (SoundConfig and both sample sliders).
- Bumped app/RPM version to 0.4.1; replaces v0.4.0 release.

## 2026-12-22 — binary size optimization and 2 MB target

- Added release profile: opt-level="z", lto="fat", codegen-units=1,
  panic="abort", strip="symbols"; removed unused Slint image/svg feature pulls
  (with a local Slint femtovg Cargo feature tweak) and removed
  `image-default-formats` from template deps.
- Result: RPM shrank from 8,553,277 bytes (~8.55 MB) to ~4.28 MB (4,284,677
  bytes), binary stripped from 20.9 MB to 7.1 MB.
- Lower bound analysis: even `xz -9` on the stripped 7.1 MB binary is ~3.4 MB.
  Reaching the requested <=2 MB (or 0.5 MB) is not possible while Slint +
  FemtoVG + parley/harfrust/fontique/swash and zbus remain linked. Requires the
  planned own-renderer migration (own minimal OpenGL renderer + simple text
  layout/rasterization or system FreeType) and likely replacing zbus with a
  minimal D-Bus implementation.

## 2026-12-23 — Playground FPS limit choice

- Added `choice fps_limit "FPS limit" options="5,15,30,60,120,Not limited"
  value=4` to Playground and wired `on_fps_limit_changed` to
  `quick_ui_backend::set_max_fps` (Not limited -> None). Initial choice value
  is synchronized from `RuntimeOptions::max_fps`; default remains 120 FPS.

- Default FPS limit changed from 120 to 30 (DEFAULT_MAX_FPS=30 and Playground
  fps_limit value=2); runtime choices unchanged (5/15/30/60/120/Not limited).

## 2026-12-23 — generated `.qui` documentation and ./do qui-documentation

- Added `quick-ui-compiler::docs::render_markdown_documentation()` with a
  component schema covering title, label, action, toggle, slider, progress,
  input, textarea, number, choice, multi, time, date and color, plus language
  structure and common conventions.
- Added `./do qui-documentation` in xtask: generates Markdown, opens it in
  `less -R` on a terminal, prints to stdout for pipes/AI (`--print`), or writes
  a file with `--output FILE`.

- Renamed documentation command to `./do qui documentation` (subcommand style,
  consistent with `rpm build` / `rpm deploy`).

- `./do qui` with no subcommand now prints `qui` help; `./do qui help` does the
  same. `./do qui documentation` renders ANSI-formatted terminal docs and pages
  them with `less -R`; non-terminal output / `--print` / `--output` still use
  Markdown.

- Moved component library implementation out of `ui/` to `framework/quick_ui.slint`
  (not hidden; visible but outside the app-authoring area). Developers normally
  only edit `.qui` files in `ui/`, and can open `framework/quick_ui.slint` when
  they want to customize component rendering or extend components.

## 2026-12-23 — component docs generated from Rust component definitions

- Added `crates/quick-ui-compiler/src/components.rs`: real Rust component structs
  (`Title`, `Slider`, `Input`, ...) with doc comments on structs and fields.
  `Option<T>` marks optional parameters; marker types live in
  `component_types.rs`.
- Added `metadata.rs` which reads `components.rs` via `include_str!`, extracts
  summaries/parameter docs/types, and supplies component validation metadata.
- Rewrote `docs.rs` to generate Markdown and ANSI terminal docs entirely from
  that extracted metadata (no duplicated component/parameter descriptions);
  Rust access lines are derived from component keyword/fields. Parser now uses
  metadata for allowed properties and mandatory-property validation.

## 2026-12-23 — PC keyboard good/bad action keys

- Global key handling in generated menus now maps Enter to activate/good (same
  as Right Arrow) and Escape/Backspace to cancel/bad (same as Left Arrow), in
  addition to arrow navigation. While editing a text field the keys still go
  to the input.

- Fixed leaving text edit mode from PC keyboard: `QuickUiInput` now intercepts
  Escape in its TextInput `key-pressed` callback and forwards to the menu's
  cancel/exit-editing path; Backspace and Left Arrow remain available to the
  text editor.

- Added vim navigation keys for PC: `j`/`k` = down/up select, `l` = right /
  good/activate, `h` = left / bad/cancel. Typing in text inputs still works
  because key-focus rejects while editing.

## 2026-12-23 — accelerated time/date/color picker adjustment

- Added picker repeat acceleration: consecutive adjustments in the same
  direction build a repeat streak (resets on opposite direction, field switch
  or close) and scale the step through 1x, 2x, 4x, 8x, 16x, 32x thresholds
  stored in `QuickUiMetrics`. Applied to time, date and color pickers; verified
  color red 58 -> 94 after 10 held ups, then direction change 93.

- Added calm-mode return to accelerated pickers: shared `picker-accelerated-step`
  checks `animation-tick()` against `QuickUiMetrics.picker-calm-timeout` (350 ms);
  a pause resets the repeat streak so the next adjustment is 1×.
- Introduced the `AcceleratedAdjustment` marker trait in `component_types.rs`
  and implemented it for `Time`, `Date`, `Color` in `components.rs`; metadata
  extracts the trait implementations and generated docs automatically include
  the acceleration/calm behavior for those components (not for slider/choice/etc).

## 2026-12-23 — shell tab completion for ./do

- Added `completions/do.bash`, `do.zsh`, `do.fish` covering top-level commands,
  `qui documentation|help`, `rpm build|deploy`, options and backend values.
- Added `./do completion [bash|zsh|fish]` to print the completion script and
  documented how to source it in the README.

## 2026-12-23 — completions generated from a single CLI definition

- Added `xtask/src/cli.rs` with declarative CLI command/subcommand/option/
  argument data (help descriptions, aliases, value kinds).
- Added `xtask/src/completion.rs` to generate bash, zsh and fish completion
  scripts from that tree at runtime (`./do completion <shell>`).
- Generated `./do help`, `./do qui help` and all completion scripts from the
  same definition; removed the hand-written `completions/do.{bash,zsh,fish}`
  files so commands/options only need updating in `cli.rs` (plus dispatch).
- Dispatch option parsing now uses the option names/aliases from the same
  option specs; added xtask unit tests covering help and all generated shells.

- Simplified generated `./do help` / `./do qui help` back to the concise flat
  command list and compact option groups while still deriving command names,
  usages, option labels/descriptions and notes from `xtask/src/cli.rs`.

- Added top-level `./do documentation` shorthand (alias of `./do qui
  documentation`) so `./do docu<TAB>` completes to `documentation`; kept
  `./do qui document/TAB` completion working and kept the alias out of help.

## 2026-12-23 — documentation show/file subcommands and section help

- Promoted documentation to top-level `./do documentation` with subcommands
  `show` and `file [FILE]` (replacing the old `./do qui documentation` and
  `--print`/`-o` flags). `show` pages ANSI docs on a terminal and prints
  Markdown when piped; `file` writes Markdown to FILE or default
  `target/qui-documentation.md` and prints the path.
- Bare section commands now print their section help: `./do documentation`,
  `./do rpm` (previously defaulted to build), and `./do completion` (previously
  defaulted to bash). Removed the old `qui` wrapper; `completion <shell>`
  remains explicit and `rpm build`/`deploy` remain explicit.
- Generalized positional argument completion (choices/file) in bash/zsh/fish
  generated scripts, including file completion for `documentation file`.
  Verified generated bash/zsh/fish completion scripts and interactive tab
  completion for `./do docu<TAB>` -> `documentation` and
  `./do documentation sh<TAB>` -> `show`.

- Handle broken stdout pipes quietly in `./do` output helpers so e.g.
  `./do completion bash | source` (fish-style pipe misuse in bash) no longer
  panics with "failed printing to stdout: Broken pipe"; bash users must use
  `eval "$(./do completion bash)"`.

- Clarified completion activation help/README: bash/zsh use `eval "$(./do
  completion bash|zsh)"` (or bash `source <(...)`); `| source` is fish syntax.

## 2026-12-23 — ./do completion <shell> enable/disable/status

- Added completion installer actions for bash, zsh and fish:
  `./do completion <shell> enable|disable|status`.
- Enable writes a generated script snapshot to
  `$XDG_DATA_HOME/quick-ui/completions/do.<shell>` and adds a marker-delimited
  `source '...'` block to `~/.bashrc`, `${ZDOTDIR:-$HOME}/.zshrc`, or
  `$XDG_CONFIG_HOME/fish/config.fish`; disable removes both; status reports
  enabled/outdated/disabled. Idempotent and re-enable refreshes snapshots.
- Generalized positional argument completion to multiple arguments with fish
  `__fish_is_nth_token` indexing, so `completion <shell> <action>` completes
  shell names and then enable/disable/status; bash helper now clears COMPREPLY.
- Verified enable/status/disable in temp HOME for all shells and sourced the
  generated bash/zsh/fish scripts; tests pass.

## 2026-12-23 — v0.5.0 release

- Bumped app/RPM version to 0.5.0.
- Built `quick-ui-0.5.0-1.aarch64.rpm` (4,295,979 bytes, ~4.1 MB) and
  `quick-ui-0.5.0-1.src.rpm`; `./do check` passes (13 backend + 11 compiler
  tests) and `./do rpm build` is warning-free.
- Published release v0.5.0 with updated notes/assets and removed older v0.4.1
  and v0.3.0 releases.

## 2026-12-23 — Quick App fork and bridge architecture planning

- Copied the Quick UI template into `/home/jack/w/quick-app` (without build
  caches) as the starting fork; inherited app, `.qui` compiler, tests and
  `./do` tooling remain unchanged and buildable.
- Added `ARCHITECTURE.md` describing the planned transport-/frontend-agnostic
  architecture: shared Rust protocol data types, switchable bridge traits,
  semantic UI mode and pre-rendered display-list mode (for UART/MCU clients
  without a GUI library), capabilities/framing/CRC/resync, normalized input
  actions, target clients (native, web, mobile, embedded, CLI), safety model,
  migration stages and open design questions.
- Added a fork note and architecture link to `README.md`; tracked planned
  bridge milestones in `TODO.md`.

## 2026-12-23 — semantic HTML client bridge (`./do web`)

- Added `crates/quick-ui-bridge` with shared JSON protocol types
  (`protocol.rs`), a toolkit-agnostic menu session state machine mirroring the
  generated Slint behaviour (`session.rs`), and a small synchronous HTTP server
  (`server.rs`) serving state/actions/assets and the embedded web frontend.
- Added `web/index.html`, `web/style.css`, `web/app.js`: framework-free HTML
  client that reproduces the Quick UI monochrome metrics/colors, selected
  inversion, swipe/hold-drag gestures, PC keyboard/vim keys, inputs, choosers,
  time/date/color pickers with acceleration/calm return, submenu history,
  back dot, centered selected row, and WebAudio sound cues.
- Added `crates/quick-ui-web` binary and `./do web [--port PORT]` command
  (auto-completed via the shared CLI definition). Quit action stops the bridge.
- Added bridge/session tests (selection/theme, input editing/truncation,
  submenu/choice/multi/history, time/date/color acceleration, quit/sound
  settings) and launcher port parsing tests; `./do check` now runs them.
- Verified in Playwright Firefox: main/playground/inverted screenshots, keyboard
  and pointer swipes, input editing with Backspace/LeftArrow/Escape, chooser
  selection, multi toggle, pickers, back navigation, and zero page errors.

- Documented the platform promise and bridge roadmap in `README.md` and
  `ARCHITECTURE.md` (native/web/Sailfish done or prototyped; UART/MQTT/MODBUS,
  iOS/Android, Windows/macOS planned; conformance tests as progress
  back-propagation for AI/developers). Noted that Quick App itself is not
  published yet; only the Sailfish template v0.5.0 is published.

## 2026-12-23 — server-rendered ANSI terminal bridge (`./do tui`)

- Added `ansi.rs`: server-side character-grid renderer matching the
  monochrome Quick UI hierarchy with reverse-video selection, right-aligned
  titles, ON/OFF toggles, `[###---]` sliders/progress, inputs with editing
  caret, submenu/back dots, choice/multi/time/date/color overlays, theme
  inversion and selected-row centering.
- Added `tui.rs`: telnet (echo/SGA/NAWS negotiation) and raw TCP ANSI server
  with line-diff redraws, alternate-screen restore, escape-sequence key
  parser, UTF-8 input, input editor with Backspace/Delete/Left/Right/Home/End
  and max-length/numeric handling, cleaned up selection/history/quit flow.
- Added `quick-ui-tui` binary and `./do tui [--listen HOST:PORT] [--raw]
  [--size COLSxROWS]`; integrated with generated help/completion and
  `./do check`.
- Verified raw TCP with a Python/pyte client (selection, slider edit, input
  editing `Bob` -> `BXo`, submenu/back dot, overlays) and real `telnet` pty
  with 90x28 NAWS resize; tests pass: 13 bridge + 1 web + 1 tui + backend/
  compiler suites.

- Added `screenshots/` to the repository with renamed, README-embedded captures
  of Sailfish OS, native PC (`./do dev`), HTML browser (`./do web`) and
  server-rendered ANSI terminal (`./do tui`) views; added a Screenshots section
  near the top of `README.md`.

- Added a "One app. Any screen." section near the top of `README.md` stating
  that developers build the app once and choose the rendering backend/client
  for each end user, with supported backends today (Sailfish OS, native
  Linux/PC, web HTML, ANSI terminal) and planned backends (UART/MQTT/MODBUS,
  iOS/Android, Windows/macOS) listed.
- Added GitHub remote `origin` for `boshtannik/quick-app` and pushed master.

- Updated README screenshot references to the renewed captures
  (`screenshots/web-client.png` and `screenshots/tui-client.png`) and removed
  the replaced `html-client.png` / `tui-playground.png` files.

## 2026-12-23 — dual MIT / GPL-3.0 licensing

- Added `LICENSE-MIT` and `LICENSE-GPL-3.0` so users can choose either the
  MIT License or GNU GPL v3.0-or-later.
- Updated Cargo manifests, `template.toml`, and README with the dual-license
  SPDX expression `MIT OR GPL-3.0-or-later` and a License section.

- Added the playful note that even FAX or regular postal mail could
  theoretically be a UI backend/bridge (README + ARCHITECTURE).

## 2026-12-26 — shared picker field navigation and bad-gesture cancellation

- Added the `FieldNavigation` trait with default right/good (next field,
  wrapping) and left/bad (previous field; `None` on leftmost so the gesture
  cancels) navigation in `component_types.rs`; implemented it for `Time`
  (`FIELD_COUNT = 2`), `Date` (`3`) and `Color` (`3`) in `components.rs`.
  Metadata extracts the trait/field count and generated docs describe the
  shared navigation.
- Refactored generated Slint menus to use shared `picker-next-field` and
  `picker-previous-field` helpers plus field counts from component metadata
  instead of per-component hardcoded modulo arithmetic. Left/bad now moves a
  picker to its previous field whenever possible and only closes the picker
  from the leftmost field. Added reusable `QuickUiPickerField` component and
  used it for all time/date/color field boxes in `framework/quick_ui.slint`.
- Refactored the bridge session to one shared `Picker` overlay state using the
  same compiler trait helpers. Added `picker_field_navigation_and_bad_cancellation`
  covering time, date and color field wrapping/back-step/cancel semantics and
  updated the existing picker test for the new bad-gesture behavior.
- `./do check` passes (13 backend, 12 compiler, 14 bridge, 1 tui and 1 web
  tests plus workspace check).

## 2026-12-26 — quick picker escape and right-only field cycling

- Kept the shared `FieldNavigation` trait and one shared picker overlay state,
  but removed backward field stepping on left/bad: from any field left/bad now
  closes the time/date/color picker immediately, and right/good cycles the
  active field with wraparound. No need to walk back to the first field to
  escape the picker.
- Updated generated Slint, bridge session, docs/README and tests accordingly;
  `./do check` and RPM deployment follow.

## 2026-12-26 — template architecture profiles (monolith, client-server, mesh)

- Added `crates/quick-app-core`: `Architecture` profiles plus replicated
  `AppCore` settings with deterministic last-writer-wins merge stamps
  `(Lamport counter, node id)` and peer convergence tests.
- Refactored the bridge `Session` to use `AppCore` for theme, sound/vibration,
  volume, FPS and vibration settings. Added `Session::with_core`,
  `Session::new_for_node`, `core_snapshot()` and `merge_core()` with UI
  round-trip synchronization; native `src/main.rs` now also drives `AppCore`.
- Extended the HTTP bridge with `/api/mesh/state` and `/api/mesh/merge`;
  added `serve_mesh` / `serve_mesh_on` with a background peer pull/merge loop
  and a new `crates/quick-ui-mesh` node launcher (`./do mesh --id node-a
  --listen 127.0.0.1:8080 --peer http://127.0.0.1:8081`).
- Added `./do new <dir> [--arch monolith|client-server|mesh] [--id ID]
  [--name TITLE] [--summary TEXT]`: copies the template (excluding build
  caches/VCS), rewrites `template.toml` with the architecture, Cargo
  package/bin names, desktop file and icon names, and prints profile-specific
  next commands. Added `architecture` to `template.toml`.
- Extended `./do check` to run `quick-app-core`, `quick-ui-mesh` and `xtask`
  tests; documented the three profiles in README/ARCHITECTURE/TODO.
- Verified a two-node local mesh `node-a <-> node-b` syncs a toggled invert
  state through the HTML API.

## 2026-12-26 — stabilize template and scaffold Slint-free SDL2 renderer

- Committed and pushed the template architecture profiles + picker field
  navigation (`8965e4a`) and tagged `preview-2026-12-26`; verified a generated
  mesh project with `./do new` and a full `./do check` inside it.
- Added `crates/quick-ui-renderer` as a Slint-free renderer scaffold using only
  SDL2: a minimal SDL2 window/event/renderer FFI host, built-in 8x12 bitmap
  font, `Canvas` primitives, `draw_ui(&UiState)` for rows/sliders/inputs/
  pickers/overlays, and keyboard + touch/mouse swipe mapping to `ClientAction`.
- Added experimental `./do sdl2` launcher (`quick-ui-sdl2` binary) that runs
  the same `.qui` program through `Session`/`UiState` without Slint. The
  existing Slint `./do dev` remains default until parity; `quick-ui-backend`
  and `framework/quick_ui.slint` are untouched in this step.
- Extended `./do check` to include the renderer tests; updated TODO/README/
  ARCHITECTURE with the migration status.

## 2026-12-26 — complete Slint removal and switch native app/RPM to SDL2

- Extracted `quick-ui-platform` (SDL audio, Sailfish vibration and Maliit IME
  bridge) and moved the SDL2 renderer to it; added SDL2 text editor handling,
  caret drawing, IME commit/key/area events and runtime sound/vibration/FPS
  sync in `crates/quick-ui-renderer`.
- Switched the root `quick-ui` binary to compile the validated `.qui` program
  into the shared `Session` and run the SDL2-native renderer. `src/platform.rs`
  locates UI data in development or installed layouts and selects desktop
  (480x800) vs Sailfish (720x1280, scale 3) presets. The renderer sets a logical
  canvas size and handles resize, icon, mouse/touch/swipe, keyboard and IME.
- Removed the Slint/FemtoVG backend (`crates/quick-ui-backend`), the Slint
  component library (`framework/quick_ui.slint`), the root Slint/Slint-build
  dependencies and the `quick-ui-sdl2` experimental binary/`./do sdl2` command.
  The `.qui` compiler now only parses/validates/docs; Slint code generation is
  gone and `build.rs` validates declarations at build time.
- Updated RPM packaging to install UI data under `/usr/share/<app-id>/` so
  installed binaries locate `ui/screens/main.qui`; verified `./do rpm build`
  produces a 716 KB aarch64 RPM linking only SDL2/libc/libgcc, and verified
  `./do new` projects outside `/home/jack/w` now build without a sibling Slint
  checkout.
- Updated README, PLAN, ARCHITECTURE and TODO to describe the SDL2-native
  framework; `./do check` passes across platform, compiler, bridge, renderer,
  web/tui/mesh and xtask suites.

## 2026-12-26 — embedded antialiased TrueType font

- Replaced the built-in 8x12 bitmap font with `assets/fonts/DejaVuSansCondensed.ttf`
  (Bitstream Vera license, license file committed) rasterized at physical pixel
  size with the pure-Rust `ab_glyph` crate. Glyphs are cached as alpha SDL
  textures tinted per draw call, so no FreeType/fontconfig/SDL_ttf runtime
  dependency is needed and PC/Sailfish output matches.
- Reworked text layout for proportional metrics: measured widths/kerning,
  ellipsis fitting, pixel-width word wrapping, and caret positions in single-
  and multi-line inputs. Renderer now draws in physical pixels with manual
  logical scaling (no SDL logical-size upscaling of text).
- Added font metrics/antialias tests and verified a host preview render with
  antialiased glyph coverage; removed the old `font_data.rs` bitmap table.

## 2026-12-26 — build-time cached font atlas

- Moved font rasterization to `crates/quick-ui-renderer/build.rs`: the bundled
  DejaVu Sans Condensed TTF is converted at build time into an antialiased
  alpha atlas for the target pixel scale (3x on aarch64/Sailfish, 1x on
  desktop). The runtime renderer parses this compact atlas directly; `ab_glyph`
  is now a build-dependency only and no font parser/system font library is
  linked into the app.
- Added content-hash caching in Cargo's `OUT_DIR` (`font_atlas.bin` +
  `font_atlas.hash`), with `rerun-if-changed` for the font; touching the font
  without changing bytes reuses the cached atlas.
- Included `Cargo.lock` in `./do new` projects so scaffolded projects start
  with pinned dependencies. Documented the bundled font/generator.
- Restyled the focused active slider to use the same muted track plus active
  line as normal slider rows instead of a bordered track.

## 2026-12-26 — backend-neutral NativeHost boundary

- Split `quick-ui-renderer` into a backend-neutral `native.rs` (input/edit/IME
  loop, swipe recognition, frame pacing, platform sync, `NativeHost` trait and
  `run_with_host`) and an SDL2-specific `sdl.rs` (`SdlHost` implementing
  `NativeHost` with SDL2 window/events/canvas/glyph textures).
- Preserved `run_native`/`run_with_session` wrappers for the template binary;
  added a mock-host test proving the loop works without SDL2 and documented
  how a Wayland/framebuffer/mobile host can replace SDL2.

## 2026-12-26 — example UI scale slider

- Added `slider ui_scale "UI scale (%)" min=50 max=200 step=10 value=100` to
  the Playground example and an `ui_scale` (0.5..2.0) replicated field to
  `AppCore`; `Session` maps it to/from the slider and includes it in `UiState`.
- Applied dynamically in the SDL2 host via `NativeHost::set_ui_scale`:
  effective logical size and canvas scale update immediately, glyph textures
  use linear scaling from the build-time atlas. `NativeHost` defaults to
  ignoring scale so fixed-grid/future backends can opt out.
- Applied in the HTML client with a CSS transform and scaled swipe threshold;
  the ANSI/TUI client deliberately ignores it.
- Added AppCore, Session, renderer mock-host and SDL logical-size tests.

## 2026-12-26 — stable swipe coordinates across UI-scale changes

- Root cause of asymmetric slider swipes while scaling UI: pointer events were
  converted to logical pixels using the current UI scale, while an active swipe
  retained its start position from the old logical coordinate space. Changing
  scale mid-drag compressed/expanded the coordinate space and injected extra
  swipe steps.
- Established the contract: `NativeHost` delivers pointer coordinates as
  window-normalized `0..1` values; `native::Swipe` captures the logical surface
  size on pointer-down and uses it for the entire gesture (threshold included).
  A UI-scale change during a drag no longer jumps or changes intensity; the
  next gesture uses the new scale.
- Updated SDL2 host to emit normalized mouse/touch coordinates, updated the
  HTML client to freeze its swipe threshold per gesture, and added a regression
  test for scale changes mid-swipe.

## 2026-12-26 — scale-independent swipe intensity

- Corrected UI-scale gesture compensation: `Swipe` now captures both logical
  surface size and UI scale on pointer-down and multiplies them, cancelling the
  layout scale so the physical normalized threshold stays constant (24 base
  units * device scale). Previously the threshold scaled with UI scale, making
  smaller UI produce more events per physical swipe and larger UI fewer.
- Web client likewise keeps a constant `SWIPE_STEP` in screen pixels instead of
  multiplying it by `ui_scale`.
- Added a regression test verifying identical normalized gestures produce one
  step at 50%, 100% and 200% UI scale.

## 2026-12-26 — v0.6.0 template release

- Phone verification passed for Maliit keyboard handling, numeric keyboard,
  cursor-at-end, multiline editing, audio and vibration; swipe intensity is now
  constant across UI scales.
- Bumped the template/RPM and workspace crate versions to 0.6.0 and synced the
  older `sailfish-quick-ui-template` remote branch with the current Quick App
  template code.
