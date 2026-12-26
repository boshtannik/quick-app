# Quick UI — TODO and development tracker

All user requests are tracked here so we can follow them one by one.
Status: `[x]` done, `[ ]` pending, `[~]` partially done.

## Architecture / no Slint

- [~] **Remove Slint completely and build our own clean framework.**
  The current prototype still uses Slint for the production native UI, but the
  first Slint-free scaffold now exists in `crates/quick-ui-renderer` /
  `./do sdl2` (SDL2 window/event loop, bitmap font, `Canvas` over `UiState`,
  no Slint dependency). Still to do:
  - reach visual/interaction parity (layout, text editing, pickers, audio) and
    switch the default native app/binary to the renderer;
  - own GPU renderer/UI engine (no Slint, no third-party UI/widget libraries);
  - own text layout/rendering and own text-input/IME model;
  - own declarative language (our `.qui` compiler is already ours, but must no
    longer generate Slint code);
  - own platform/input/window layer and Maliit integration, keeping SDL2 or
    whatever minimal system layer we decide is allowed.
- [ ] **No other dependencies.** Audit and remove third-party crates
  (`slint`, `i-slint-*`, `zbus`, etc.) according to the final decision on which
  OS/system libraries (e.g. SDL2/OpenGL/font rendering) are acceptable.
- [ ] **Documentation must not claim Slint once removed.** Current `PLAN.md`
  and `LOG.md` still mention Slint because the prototype really still uses it;
  rewrite docs to describe only our own framework after the migration.

## Rust compiler discipline / typing

- [x] Replace raw sound action strings (`"good"`, `"bad"`, `"error"`,
  `"select"`) with typed enums in the UI callback and backend audio API.
- [x] Treat the Rust compiler as a friend: follow its diagnostics; do not fight
  it and do not silence warnings. Keep builds warning-free.
- [x] Use named constants for defaults in the compiler (slider min/max/step,
  number default) instead of magic numbers.
- [x] Move UI metrics to named `QuickUiMetrics` constants (heights, spacing,
  font sizes, opacities, swipe step, dot sizes, etc.).
- [ ] Continue auditing for magic numbers/raw strings (including remaining
  parser command tokens and future own-engine code), preferring enums/constants
  and Rust's type system.

## Appearance and navigation

- [x] GTA V-style monochrome interface: black background, white elements,
  labels, sliders, toggles.
- [x] Selected item inverted (white background, black text), except text and
  number inputs, which keep their own non-inverted styling with a selection
  marker/border.
- [x] Theme colors configurable by developer (background, foreground, selected
  background/foreground).
- [x] Title section in menus and submenus, with title text aligned to the right
  while normal items are left-aligned.
- [x] Submenu indicator: dot at the right end of any element that opens a
  submenu (`action ... to=<menu>`).
- [x] Back indicator: dot in the upper-left corner on submenus, Silica-style.
- [x] Return to previous menu works via navigation stack (swipe left / cancel
  on submenu pops the stack). No "Back" buttons are needed or shown in menus.
- [x] Example "Playground" submenu placed above "About", with varied controls.
- [x] Additional nested "Advanced" submenu inside Playground.
- [x] Playground is functional: "Sound effects" toggle enables/disables audio
  and "Sound volume" slider controls volume.
- [x] Single-choice and multi-choice components:
  - `choice <id> "label" options="A,B,C" value=0` (int value/callback);
  - `multi <id> "label" options="A,B,C" value="0,2"` (per-option bools/callback);
  - both open as chooser submenu overlays, use up/down/right/left, and show the
    back dot.
- [x] Choice/multi generate typed Rust data (`quick_ui_model.rs`):
  - choice -> Rust enum with `from_value` / `as_value` / `label` and `INITIAL`;
  - multi -> Rust struct of bool fields with `from_flags` / `flags` /
    `OPTION_LABELS`; examples update typed app state in `src/main.rs`.
- [x] Choice rows show the selected option on the right before the dot; multi
  rows show `<number selected>/<number available>` (e.g. `2/2`) in that spot.
  Fixed multi count expression precedence so values show `2/2`, not `110/2`.
- [x] Playground Features multi controls real app state (Sound effects,
  Vibration), Vibro strength maps to backend vibration strength, and FPS limit
  choice (5/15/30/60/120/Not limited) drives the real frame limiter.
  Removed placeholder Difficulty choice and Turbo mode toggle/option since they
  had no real behavior.
- [x] Input/textarea style parameter: `style=underlined` (default, line under
  text, no box border), `style=bordered`, or `style=none` (no border/line).

## Gestures and input

- [x] Swipe-only interaction: up/down select, right activates, left cancels.
- [x] PC keyboard support: arrow keys — right = activate/good, left = cancel/
  bad, up/down = previous/next selection.
- [x] Hold + drag up/down navigates multiple items in one finger action
  (step-based continuous selection while dragging).
- [x] Reversing the drag without lifting the finger navigates in the opposite
  direction with the same multi-step behavior.
- [x] Slider behavior: good/right action opens slider edit mode showing only
  the slider component; hold+drag up/down (or Up/Down keys) changes the value
  by step (swipe up increases, swipe down decreases); bad/left swipe exits
  slider edit mode without changing the menu selection.
- [x] Returning from a submenu preserves each menu's selected row position.
- [x] Sound config passed at app initialization via
  `RuntimeOptions { sound: SoundConfig { enabled, volume } }`; runtime
  `set_sound_enabled` / `set_sound_volume` APIs back the Playground controls.
- [x] Vibration mode implemented through Sailfish ngfd system D-Bus service
  (`com.nokia.NonGraphicFeedback1.Backend`, interface
  `com.nokia.NonGraphicFeedback1`) with typed
  `VibrationStrength { Weak, Normal, Strong }` and
  `VibrationConfig { enabled, strength }` in `RuntimeOptions`; runtime
  `set_vibration_enabled` / `set_vibration_strength`; `vibrate()` fires on UI
  sound events. Playground Features/Vibro strength control it. Verified D-Bus
  calls directly on the phone return event ids; user confirmed pulses are felt
  and the named strengths are usable (`touch_weak` / `short` / `strong`).
- [x] Input `max-length=<positive int>` property (default 128) with compiler
  validation and Rust hook truncating text by character count; sample fields
  declare appropriate limits.
- [x] Number inputs request numeric keyboard with both Qt hints
  (`ImhDigitsOnly | ImhPreferNumbers`) and Maliit `contentType=Number` (1).
- [x] Default multiline input is underlined; main "Quick UI" notes field no
  longer overrides to bordered.
- [x] Text/number input activation puts cursor at the end of existing text.
- [x] Number input requests a numeric keyboard from Sailfish via Maliit hints
  (`ImhDigitsOnly`, prediction/autocapitalization disabled). Needs phone
  verification.
- [ ] Refine final usability gestures for sliders and text fields after device
  testing (currently slider right/left = increase/decrease; input right =
  focus, left = leave editing).

## Audio

- [x] Procedurally generated WAV files in `assets/sounds/`:
  `select.wav`, `good_action.wav`, `bad_action.wav`, `error.wav`.
- [x] Sounds played through SDL audio and referenced via typed `Sound` enum.
- [ ] Final tuning of pitches/durations/volumes and behavior after phone test.

## Tooling / template

- [x] Separate project at `/home/jack/w/quick_ui`, own `./do` entry point
  (`check`, `dev`, `rpm build`, `rpm deploy`) like the previous template.
- [x] Line-based `.qui` declarative language, no curly braces; standalone menu
  files and reusable fragments via `include`.
- [x] Build-time parser/validator so invalid UI declarations fail the Rust
  build; tests in `crates/quick-ui-compiler`.
- [ ] Port the compiler target from Slint codegen to the own framework's codegen
  and update tests accordingly.
- [x] README / publishing setup for the template; latest published release
  is `v0.5.0` "Qui example" (older releases removed).

## Verification checklist

- [x] Compiler tests (parser, includes, validation, submenu targets,
  choice/multi/input-style/max-length parsing; 6 tests).
- [x] Backend tests (IME helpers, keyboard overlap, audio WAV parsing, sound
  volume scaling; 13 tests).
- [x] Offscreen verification of keyboard arrows, hold-drag steps, reversal
  without lift, slider edit mode, chooser selection, title right alignment,
  back dot, submenu dot, slider filled progress, underlined inputs.
- [x] `./do check` (13 backend tests + 6 compiler tests) and warning-free
  aarch64 `./do rpm build` pass after this pass.
- [x] Re-ran `./do check` (13 backend + 5 compiler tests) and warning-free
  aarch64 `./do rpm build` after the latest changes.
- [ ] PC manual `./do dev` test.
- [x] Phone test confirmed vibration works and named strength levels are usable
  (weak `touch_weak`, normal `short`, strong `strong`).
- [ ] Phone test remaining: numeric keyboard, cursor-at-end, max-length,
  right-aligned titles, submenu/back dots, playground navigation, hold-drag
  selection, audio.


## Quick App bridge architecture (planning)

- [x] Provide three application architecture profiles from one template:
  **monolith** (native in-process), **client-server** (`./do web` / `./do tui`),
  and **node-to-node mesh** (`./do mesh` with replicated `AppCore` LWW sync);
  `./do new <dir> --arch monolith|client-server|mesh` scaffolds a project.

- [x] Fork Quick UI template into `/home/jack/w/quick-app`.
- [x] Document the transport-agnostic / frontend-agnostic architecture in
  `ARCHITECTURE.md` (shared Rust protocol types, bridge traits, semantic and
  pre-rendered display-list modes, UART/TCP/HTTP transports, safety model).
- [x] Implement shared typed bridge messages/actions and JSON codec
  (`crates/quick-ui-bridge/src/protocol.rs`).
- [x] Implement semantic bridge session state machine and HTTP server
  (`crates/quick-ui-bridge`).
- [x] Add HTML/CSS/JS client matching the monochrome Quick UI look and input
  model (`web/`, launched with `./do web [--port PORT]`).
- [x] Add server-rendered ANSI terminal client (`./do tui`, telnet/raw TCP,
  editor/caret, picker overlays, back dot, menu history, NAWS resize).
- [ ] Extract transport/session/frontend traits and add loopback/TCP adapters.
- [ ] Implement bounded pre-rendered display-list mode for embedded UART client.
- [ ] Add MQTT bridge (shared protocol over MQTT topics/payloads).
- [ ] Add MODBUS bridge (shared protocol over MODBUS register/coil mapping).
- [ ] Add native Windows and macOS frontends.
- [ ] Add Android and iOS frontend adapters.
- [ ] Add bridge conformance test suite/feature contract reporting with
  back-propagated bridge-completeness progress.
- [ ] Replace Slint/FemtoVG preview with own Rust renderer.
- Note: the new Quick App bridge release is not published yet; only the
  Sailfish OS template v0.5.0 is published.
