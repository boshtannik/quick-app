# Quick UI

> **Quick App fork:** this tree is the `quick-app` fork of the Quick UI
> template, moving toward transport-agnostic and frontend-agnostic application
> bridges (native, web, mobile, embedded, CLI). See
> [`ARCHITECTURE.md`](ARCHITECTURE.md) for the architecture and platform
> promise. The new Quick App bridge release is **not published yet**; only the
> Sailfish OS template (`v0.5.0`) has been published so far. The native
> baseline and `./do` tooling come from Quick UI; the HTML client bridge
> prototype (`./do web`) is implemented in this fork.

A tiny swipe-first UI framework and template for Sailfish OS and PC, shipped
with a sample app called **Qui example**.

Quick UI is built for fast, one-finger, menu-style interfaces: a monochrome
GTA V-like look, a line-based declarative UI language with no curly braces,
compile-time validated UI definitions, a shared typed UI state, procedural
sounds, and Sailfish vibration support.

## One app. Any screen.

> **Build your app once — then choose the backend that renders its UI for each end user.**

Write the application logic once in Rust and describe the interface once in `.qui`. The same menus, callbacks, monochrome look, and swipe/keyboard interactions can reach users through different frontend bridges:

**Supported backends today**

- **Native Sailfish OS** — `./do rpm deploy`
- **Native Linux / PC** — `./do dev`
- **Web browser (HTML client)** — `./do web`
- **Terminal (server-rendered ANSI over telnet / raw TCP)** — `./do tui`

**Planned backends**

- **Embedded devices:** UART, MQTT, MODBUS
- **Mobile:** iOS, Android
- **Desktop:** native Windows, native macOS

One application core, one UI description, your choice of frontend.

> **And just for fun:** the bridge idea has no upper limit — in theory even **FAX** or **regular postal mail** could be a “backend” for sending the UI! 😄

## Screenshots

<p align="center">
  <img src="screenshots/sailfish-main.png" alt="Quick UI on Sailfish OS" width="190">
  &nbsp;&nbsp;
  <img src="screenshots/native-pc.png" alt="Quick UI on native PC via ./do dev" width="520">
</p>
<p align="center"><em>The monochrome swipe-only menu on Sailfish OS and natively on PC with <code>./do dev</code>.</em></p>

<p align="center">
  <img src="screenshots/web-client.png" alt="Quick UI HTML client in the browser via ./do web" width="480">
  &nbsp;&nbsp;
  <img src="screenshots/tui-client.png" alt="Server-rendered ANSI terminal client via ./do tui and telnet" width="480">
</p>
<p align="center"><em>The same template through the HTML client bridge (<code>./do web</code>) and the server-rendered ANSI terminal bridge (<code>./do tui</code>).</em></p>

## The Quick App promise

The goal is simple: **build a Rust core and describe the UI in `.qui` files;
the framework handles the rest.** The same application should be accessible
from whichever client/platform fits:

```sh
./do dev          # run natively on PC (native Linux done)
./do rpm deploy   # run natively on Sailfish OS (done; template published)
./do web          # build/serve the web frontend and print its address (done prototype)
```

Planned bridges after the current prototype include:

- embedded devices via **UART**, **MQTT**, and **MODBUS**;
- mobile devices: **iOS**, **Android**, **Sailfish OS** (done);
- **web interface** (done prototype), **native Linux** (done);
- **native Windows** and **native macOS**.

The framework is intended to be self-complete and well structured so that
adding a bridge to a new platform is a matter of guided work (for example a
few prompts to an AI plus the framework's conformance tests). Framework tests
check whether a target backend implements the features defined by Qui
Framework; that gives developers and AI a clear, back-propagated view of bridge
completeness. The component set is intentionally compact, so each bridge has a
bounded and measurable implementation scope.

## Who is it for?

Quick UI is for quick application development and prototyping: small tools,
settings panels, launchers, control menus and utilities that should be usable
with **one thumb only** — swiping up/down to move, right to open/accept, and
left to go back/cancel.

## Plug and go

```sh
git clone https://github.com/boshtannik/sailfish-quick-ui-template.git
cd sailfish-quick-ui-template

./do dev        # run on PC with the SDL2-native renderer
./do web        # serve the same example through the HTML client bridge
./do tui        # serve server-rendered ANSI terminal UI over telnet/raw TCP
./do mesh --id node-a --peer http://127.0.0.1:8081  # run a mesh node
./do new ../my-app --arch client-server  # scaffold another architecture
./do check      # backend + compiler + bridge tests and workspace checks
./do rpm build  # build the aarch64 RPM
./do rpm deploy --sshlogin user@host --sshpass 'password'  # run on phone
./do documentation show  # browse the .qui component reference in less
./do documentation file  # write Markdown reference (default target/qui-documentation.md)
```

`./do documentation` prints help for the documentation section.
`./do documentation show` generates a styled terminal reference of all `.qui`
components (mandatory/optional parameters and shared Rust state) and opens it in `less`
for searching/navigation; when piped/non-terminal it prints Markdown instead.
`./do documentation file [FILE]` writes Markdown to `FILE` (default
`target/qui-documentation.md`) and prints the path.

No Sailfish SDK is required. `./do rpm deploy` copies the RPM to the phone and
installs it explicitly with `devel-su`; no questions are asked when
`--sshlogin` and `--sshpass` are given.

### Architecture profiles

The same template provides three application architectures. Create a fresh
project with the profile you want:

```sh
./do new ../harbour-mygame --arch monolith --name "My Game"
./do new ../harbour-myclient --arch client-server --name "My Client"
./do new ../harbour-mymesh --arch mesh --name "My Mesh"
```

- **monolith** — app core and native frontend in one process. Run with
  `./do dev` / `./do rpm deploy`.
- **client-server** — app core hosted by the bridge server with HTML and ANSI
  terminal clients. Run with `./do web` or `./do tui`.
- **mesh** — every peer runs a node with the HTML frontend and periodically
  exchanges replicated app-core snapshots with other peers. Run / test locally:

  ```sh
  ./do mesh --id node-a --listen 127.0.0.1:8080 --peer http://127.0.0.1:8081
  ./do mesh --id node-b --listen 127.0.0.1:8081 --peer http://127.0.0.1:8080
  ```

All profiles share `crates/quick-app-core` (`AppCore` settings plus deterministic
last-writer-wins merge stamps), the `.qui` UI, compiler, frontends, and `./do`
tooling. `template.toml` records the selected `architecture = "..."`; the
`./do new` command rewrites the app id, binary name, desktop file and icon
names for the new project.

### HTML client bridge

`./do web [--port PORT]` starts a local HTTP bridge on `http://127.0.0.1:8080`
and serves the example template through a browser client. It uses the same
`.qui` menus, callbacks, monochrome look, swipe/pointer gestures, and PC keys
as the native SDL2 app; sounds play from the generated WAV assets and the
Quit action stops the bridge.

The prototype implements the semantic bridge mode from `ARCHITECTURE.md`:
- `crates/quick-ui-bridge` owns the shared JSON protocol types, menu/session
  state machine (selection, editing, pickers with acceleration/calm return,
  theme, history, sound cues), and the HTTP server.
- `web/` contains the HTML/CSS/JS client renderer (no framework/build step).
- `crates/quick-ui-web` launches the example program from `ui/screens/main.qui`.

### ANSI terminal client bridge

`./do tui [--listen HOST:PORT] [--size COLSxROWS] [--raw]` serves the same
example through a **server-rendered terminal UI**. The server owns rendering
and the bridge state; a plain terminal is the client:

```sh
./do tui                              # telnet mode on 127.0.0.1:7001
telnet 127.0.0.1 7001                 # from another terminal

./do tui --raw --listen 127.0.0.1:7001
stty raw -echo; nc 127.0.0.1 7001; stty sane   # raw TCP mode
```

It uses the same Quick UI monochrome look in character cells: reverse-video
selected rows, right-aligned titles, ON/OFF toggles, `[###---]` sliders and
progress bars, input editing with a caret, submenu dots, chooser overlays,
time/date/color pickers, back dot, and menu history. Keys match the native PC
controls (arrows or `h/j/k/l`, Enter/Right/`l` good, Esc/Left/Backspace/`h`
bad, Esc leaves editing). Telnet mode negotiates echo/suppress-go-ahead and
NAWS window resizing; raw mode is for `nc`/`socat`/serial-style clients.
Only changed terminal lines are redrawn. Sound cues are not played by the
terminal client.

### Shell completion

Tab completion for `./do` commands, subcommands and options is generated on
demand from the single CLI definition in `xtask/src/cli.rs` (the same tree that
generates `./do help`), so there are no hand-maintained shell scripts to update.
`./do completion` prints help for the completion command.

Enable completion persistently for your shell (idempotent; writes a generated
script under `$XDG_DATA_HOME/quick-ui/completions/` and a managed `source` block
in `~/.bashrc`, `~/.zshrc`, or `~/.config/fish/config.fish`):

```sh
./do completion bash enable
./do completion zsh enable
./do completion fish enable

./do completion bash status   # enabled / outdated / disabled
./do completion bash disable  # remove script + source block
```

Then open a new shell or `source` the updated rc file. After pulling changes to
the `do` CLI, re-run `enable` (or check `status`) to refresh the generated script.
Manual, non-persistent activation is still available:

```sh
eval "$(./do completion bash)"     # bash (not "| source" — that is fish syntax)
eval "$(./do completion zsh)"      # zsh (after compinit)
./do completion fish | source      # fish
```

Bare section commands print their own help: `./do documentation`, `./do rpm`,
and `./do completion`.

### Using the `.qui` language

Screens are declared in `.qui` files using plain lines, no curly braces:

```text
# ui/screens/main.qui
include ../menus/about.qui

root main

menu main
  title title "My Menu"
  label hint "Swipe up/down to select · right to activate · left to go back"
  toggle sound "Sound effects" value=true
  slider volume "Sound volume" min=0 max=100 step=10 value=30
  input name "Name" placeholder="Your name" max-length=24 style=none invert-on-selected=true
  action settings "Settings" to=settings
  action quit "Quit"
```

- `include path` at top level merges another menu file; indented `include`
  inside a menu pulls in a reusable item fragment.
- `menu <name>` starts a menu; `root <name>` picks the starting menu.
- `title` and `label` are non-selectable text (`title` is right-aligned).
- `action <id> "label" [to=<menu>]` runs an action or opens a submenu (submenu
  rows get a dot and support back-swipe navigation).
- `toggle <id> "label" value=true|false` is a boolean switch.
- `slider <id> "label" min=... max=... step=... value=...` opens a focused
  slider on good swipe; hold/drag up/down changes the value.
- `input`, `textarea`, `number` are text inputs with `placeholder`, `value`,
  `style=underlined|bordered|none` (default `underlined`, shown when selected),
  `max-length=<positive int>`, and `invert-on-selected=true|false` to invert
  colors when selected like other rows (underscore alias `invert_on_selected`).
- `choice <id> "label" options="A,B,C" value=0` is a single-choice picker;
  `multi <id> "label" options="A,B" value="0"` is a multi-choice picker
  showing `selected/total` before the dot.
- `choice` and `multi` are exposed in the shared `UiState`; the built-in
  sample wiring keeps the invert toggle, sound/vibration features, volume,
  vibration strength and FPS limit synchronized with `AppCore`.
- PC keyboard: Up/Down or `k`/`j` select, Right/Enter or `l` good/activate,
  Left/Esc/Backspace or `h` bad/cancel (vim keys); Esc leaves text editing.
- The monochrome palette switches between black-on-white and white-on-black
  through the shared `inverted` theme state.
- Playground includes a real FPS limit choice (5/15/30/60/120 FPS / Not limited, default 30)
  wired to the backend frame limiter, and a UI scale slider (50–200%, default
  100) stored in `AppCore`. The native SDL2 renderer and HTML client apply it;
  the fixed-grid ANSI/TUI client ignores it.
- `$version` in any `.qui` string is replaced at build time with the app
  version (used by the About screen).
- Sounds and vibration are configured through `AppCore` settings and applied
  by the native platform layer at startup and on change.

Edit `ui/screens/main.qui`, add reusable menus under `ui/menus/` or fragments
under `ui/screens/parts/`, then run `./do dev`.

## Why Quick UI?

- **One-finger control** — swipe up/down to select, right to open/activate,
  left to go back/cancel. Hold and drag, or reverse direction without lifting,
  to jump through several items quickly.
- **Simple UI language** — write menus in `.qui` files using plain lines;
  split reusable menus and fragments into standalone files with `include`.
- **Compiler-checked** — the build-time compiler validates declarations, so
  invalid UI structure or logic fails at compile time.
- **Own components** — monochrome menu rows, right-aligned titles, inverted
  selection, sliders, toggles, single/multi choice pickers, single-line,
  multi-line and numeric inputs with `underlined`, `bordered` or `none` styles
  and `max-length` limits, plus progress, time, date and color pickers. Rapid
  repeated time/date/color adjustments accelerate for long ranges, and pausing
  briefly returns to calm 1× precision. In time/date/color pickers, right/good
  cycles to the next field (wrapping after the last); left/bad closes the
  picker from any field.
- **Built-in feedback** — generated WAV sounds (select / good action / bad action
  / error) and configurable Sailfish vibration with weak/normal/strong strength.
- **SDL2-native rendering, no Sailfish SDK** — a small built-in renderer draws
  the shared UI state directly with SDL2 on Sailfish and PC; the aarch64 RPM
  builds with the normal Rust toolchain plus `rpmbuild`.

## Requirements

- Rust stable toolchain; SDL2 dev libraries for PC development.
- RPM builds: `aarch64-linux-gnu-gcc` and `rpmbuild`. The required libSDL2 link
  sysroot is vendored under `sysroot/`.

## Layout

- `ui/screens/main.qui` — entry screen.
- `ui/menus/` — reusable standalone menus (`about.qui`, `playground.qui`).
- `ui/screens/parts/` — reusable item fragments.
- `assets/icons/` — Sailfish launcher icon (SVG, BMP and 86/108/128/172 PNGs).
- `crates/quick-app-core` — architecture profiles and the replicated `AppCore`
  application state shared by native, client-server and mesh modes.
- `crates/quick-ui-compiler` — `.qui` parser, validator and documentation
  generator; component structs + doc comments in `src/components.rs` are the
  single source for validation metadata and `./do documentation show`.
- `crates/quick-ui-platform` — SDL audio, Sailfish ngfd vibration and Maliit
  D-Bus input-method bridge.
- `crates/quick-ui-bridge` — semantic bridge protocol, menu session state
  machine and HTTP server for the HTML client.
- `crates/quick-ui-web` — `./do web` launcher compiling `ui/screens/main.qui`
  for the HTML client.
- `crates/quick-ui-tui` — `./do tui` launcher; the ANSI renderer, input/editor
  decoding and telnet/raw TCP server live in `crates/quick-ui-bridge`.
- `crates/quick-ui-mesh` — `./do mesh` launcher: HTML frontend plus peer
  `/api/mesh/state` snapshot synchronization.
- `crates/quick-ui-renderer` — native renderer used by `./do dev` and the RPM:
  build-time generated antialiased DejaVu Sans Condensed atlas, backend-neutral
  `NativeHost` loop/input/text-editing/IME code and direct drawing of the shared
  `UiState`. `crates/quick-ui-renderer/src/sdl.rs` is the SDL2 window/input/canvas
  host; another windowing backend only needs to implement `NativeHost`.
  The separate `crates/quick-ui-renderer/build.rs` rasterizes the font via a
  build-only `ab_glyph` dependency and caches it in `OUT_DIR` by content hash.
- `assets/fonts/` — bundled DejaVu Sans Condensed font, license, and font
  generator notes.
- `web/` — framework-free HTML/CSS/JS frontend matching the monochrome Quick UI
  look and input model.
- `src/main.rs` — app entry point; `src/platform.rs` locates UI data and picks
  the desktop/Sailfish window preset.
- `ARCHITECTURE.md` — planned Quick App bridge/protocol architecture.
- `TODO.md`, `PLAN.md`, `LOG.md` — development tracker and design history.

## License

Quick App is dual-licensed for everyone to choose:

- **MIT License** — see [`LICENSE-MIT`](LICENSE-MIT)
- **GNU General Public License v3.0 or later** — see [`LICENSE-GPL-3.0`](LICENSE-GPL-3.0)

You may use, modify, and distribute this project under either license, at your
choice. Pick the one that best fits your application.

Bundled third-party assets and dependencies keep their own licenses: the
DejaVu Sans Condensed font under the Bitstream Vera license
(`assets/fonts/LICENSE-DejaVu.txt`), and the build-time `ab_glyph` font
rasterizer under its upstream license (not linked into the runtime app).
