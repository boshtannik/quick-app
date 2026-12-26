# Quick UI — TODO and development tracker

All user requests are tracked here so we can follow them one by one.
Status: `[x]` done, `[ ]` pending, `[~]` partially done.

## Architecture / SDL2-native framework

- [x] **Remove Slint completely and build a toolkit-independent framework.**
  The native app and RPM use `crates/quick-ui-renderer` on SDL2 directly:
  - SDL2 window/events, build-time generated antialiased DejaVu Sans
    Condensed atlas cached by content hash, `Canvas` drawing the shared
    `UiState` (layout, sliders, inputs, pickers, overlays, caret) with no Slint
    dependency;
  - text editing and Sailfish Maliit IME integration in `quick-ui-platform`
    and `quick-ui-renderer`;
  - `.qui` compiler validates declarations and no longer generates Slint code;
    the shared `Session` interprets the program for all frontends;
  - `./do dev` and `./do rpm build` produce/run the SDL2-native binary; the
    RPM installs UI data under `/usr/share/<app-id>/`.
- [ ] **Remaining native renderer polish:** verify visual/interaction parity on
  the phone (multiline input wrapping/caret, picker overlay layout, keyboard
  resize/safe area) and tune font sizes/weights.
- [ ] **No other dependencies.** Audit third-party crates (`zbus`, build-time
  `ab_glyph`, etc.) and keep only what is needed for OS services (SDL2, D-Bus)
  and build-time font rasterization, or justify/remove the rest.
- [x] **Documentation describes the SDL2 framework.** README, PLAN and
  ARCHITECTURE no longer describe Slint as the renderer; `LOG.md` keeps the
  historical migration trail.
- [x] **Backend-neutral native loop:** `NativeHost`/`NativeEvent` in
  `crates/quick-ui-renderer/src/native.rs` isolate input, editor/IME, frame
  pacing and drawing from the SDL2 host in `sdl.rs`; tested with a non-SDL mock
  host. Alternative windowing backends (Wayland, framebuffer, mobile) can
  implement `NativeHost` and reuse the shared renderer/font/session code.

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
- [x] Choice/multi are represented in the shared `UiState`/overlay protocol;
  built-in sample settings stay synchronized through `AppCore`.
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
- [x] Example Playground UI scale slider (50–200%, default 100), stored in
  replicated `AppCore`. Native SDL2 and HTML clients apply it (glyph/layout
  scaling while swipe intensity stays constant in physical distance); TUI
  ignores it; mesh snapshots propagate it.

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
- [x] Sound config is stored in `AppCore` and applied by the platform layer;
  Playground controls update enabled state and volume live.
- [x] Vibration mode is implemented through Sailfish ngfd system D-Bus service
  (`com.nokia.NonGraphicFeedback1.Backend`, interface
  `com.nokia.NonGraphicFeedback1`) with typed
  `VibrationStrength { Weak, Normal, Strong }`; Playground Features/Vibro
  strength control it and vibration fires on UI sound events. Verified D-Bus
  calls directly on the phone return event ids; user confirmed pulses are felt
  and the named strengths are usable (`touch_weak` / `short` / `strong`).
- [x] Input `max-length=<positive int>` property (default 128) with compiler
  validation and session truncation by character count; sample fields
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
- [x] Retire toolkit codegen from the compiler; `.qui` declarations now target
  the shared runtime `Program`/`Session` model directly.
- [x] README / publishing setup for the template; current template version is
  `v0.6.0` (previous Sailfish OS release was `v0.5.0`).

## Verification checklist

- [x] Compiler tests (parser, includes, validation, submenu targets,
  choice/multi/input-style/max-length parsing; 12 tests).
- [x] Platform tests (IME helpers, audio WAV parsing, sound volume scaling;
  8 tests) and renderer drawing tests.
- [x] Offscreen verification of keyboard arrows, hold-drag steps, reversal
  without lift, slider edit mode, chooser selection, title right alignment,
  back dot, submenu dot, slider filled progress, underlined inputs.
- [x] `./do check` passes (platform, compiler, bridge, renderer, web/tui/mesh
  and xtask tests plus workspace checks) and warning-free aarch64
  `./do rpm build` produces the SDL2-native RPM with UI data.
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
- [x] Replace the legacy renderer with the SDL2-native renderer.
- Note: the current Quick App template version is v0.6.0; the previous
  Sailfish OS template release was v0.5.0.
