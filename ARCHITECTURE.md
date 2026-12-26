# Quick App Architecture

**Status:** the native SDL2 frontend, semantic bridge, web/TUI frontends, and
three template architecture profiles are implemented. `crates/quick-app-core`
owns the shared replicated `AppCore` state and profile enum;
`crates/quick-ui-bridge` owns the JSON protocol, session state machine, HTTP
server, ANSI renderer and terminal server; `crates/quick-ui-renderer` draws the
shared `UiState` directly with SDL2; `crates/quick-ui-platform` provides SDL
audio, Sailfish vibration and Maliit IME; `crates/quick-ui-web` (`./do web`),
`crates/quick-ui-tui` (`./do tui`) and `crates/quick-ui-renderer` /
`crates/quick-ui-mesh` (`./do mesh`) are the launchers; and `./do new --arch
monolith|client-server|mesh` scaffolds a project from the selected template
profile. General pre-rendered display-list mode, MQTT/MODBUS/UART transports,
and the other client adapters remain planned.

## 1. Vision

Quick App is a Rust application core with **pluggable presentation bridges**.
The core owns application state, logic, and UI declarations; a frontend client
only renders the UI and returns normalized user actions.

The same application should be able to work with:

- a native Sailfish OS, desktop, Android, or iOS client;
- a web/HTML client (browser or Rust compiled to WebAssembly);
- an embedded display/MCU client connected over UART or another serial link;
- a CLI/text frontend;
- a remote client connected over TCP/IP, HTTP, WebSocket, or an in-process
  loopback.

The project is **not tied to Sailfish OS** and **not tied to a third-party UI
toolkit**. The native adapter uses SDL2 directly for windowing, input,
rendering, audio and platform services.

Everything that runs in the core and Rust clients remains Rust, so safety and
correctness guarantees are enforced at compile time and validated again at the
protocol boundary at runtime.

## 2. Core idea: UI as a distributed contract

Quick App separates four concerns:

1. **Application core** — state, business logic, callbacks, and authoritative
   UI model.
2. **UI description** — declared in `.qui`, compiled and validated at build
   time.
3. **Bridge protocol** — shared, typed data transferred between core and
   client.
4. **Frontend adapter** — device-specific rendering, input capture, and
   transport framing.

The core does not need to know which device or GUI toolkit is on the other
side. A client does not need to contain the application logic.

The same Rust protocol data types are intended to be shared by core and
clients. Serialization is a transport concern: the same messages may travel as
JSON over HTTP, as framed binary over TCP or UART, or as an in-process value.
If a client is written in another language (Kotlin, Swift, JavaScript), it
uses the same logical schema, ideally generated from the shared Rust
definitions.

## 3. Bridge modes

There are two primary presentation modes. Both use the same session and input
model.

### 3.1 Semantic / structured mode

The core sends declarative UI state and updates (menus, labels, selected item,
toggle states, values, input text, focus, enabled commands). The client has a
frontend renderer that understands those components and sends semantic
actions back.

Typical clients:

- native Rust frontends using a local renderer;
- HTML/JS or WebAssembly web clients;
- Android/iOS clients with native renderers;
- CLI text frontend.

This mode is flexible and allows a capable client to adapt layout and styling
to its screen. It requires the client to implement the component rendering
semantics.

### 3.2 Pre-rendered / display-list mode

The core (or a core-side renderer) turns the UI into a compact stream of
drawing commands and sends that stream to the client. The client only executes
drawing commands on its display and sends input actions back.

Examples of display commands:

- clear / set background;
- filled rectangle, outlined rectangle, line;
- text or glyph runs with font/alignment attributes;
- icon/sprite blit;
- dirty-region / tile update;
- end-of-frame marker with sequence number and checksum.

A raw framebuffer is not the default: it wastes UART bandwidth and forces
large transfers on every change. Instead use:

- dirty rectangles or tiles;
- delta updates for changed elements;
- optional local compression/RLE;
- capability-negotiated resolution, color depth, rotation, and palette;
- periodic full refresh or resynchronization fallback.

An embedded sensor/display client in this mode needs **no GUI library, no
layout engine, and no `.qui` parser**. It needs a small command interpreter,
display driver, input scanner, and the transport/framing layer. It may also be
`no_std` and allocation-free if the command set and buffers are bounded.

The two modes can be negotiated per client. A small MCU may use pre-rendered
commands over UART; a browser may use structured state or even a pre-rendered
canvas stream.

## 4. Normalized input actions

Physical input (touch swipe, keys, mouse, keypad, UART bytes) is translated by
the client into a small semantic action vocabulary shared with the core. The
core reacts to actions, not to device-specific events.

Initial action vocabulary (exact names to be finalized):

- `Previous` / `Next` — move selection up/down;
- `Good` / `Activate` — accept/open/right action;
- `Bad` / `Back` / `Cancel` — go back/left action;
- `Select` — choose an item in a picker/menu;
- `TextEdit { id, text, caret? }` or equivalent text input update;
- `TextCommit { id, text }` / `TextCancel`;
- optional `Repeat { action, count }` for accelerated holds;
- `Ping` / `Ack` / `Resync` control messages.

Text editing may need incremental edit operations or full-value updates with
size limits; the chosen representation must be bounded and safe to decode.
The client may also send physical capabilities at handshake (keys present,
touch/no touch, display size, color depth, max frame size).

## 5. Protocol and session model

### 5.1 Shared typed messages

A planned shared Rust protocol crate (working name `quick-app-protocol`) will
define:

- protocol version and capability handshake;
- UI snapshot and incremental updates/patches;
- display-list commands for pre-rendered mode;
- input actions and acknowledgements;
- errors, close/resync, heartbeat/timeouts;
- framing metadata: message type, sequence, payload length, checksum.

Illustrative envelope (not final API):

```rust
pub struct FrameHeader {
    pub version: u16,
    pub kind: MessageKind,
    pub sequence: u32,
    pub payload_len: u16,
    pub checksum: u32,
}

pub enum MessageKind {
    Hello,
    Capabilities,
    UiSnapshot,
    UiPatch,
    DisplayList,
    InputAction,
    Ack,
    Error,
    Resync,
}
```

### 5.2 Trait boundaries

The exact trait signatures depend on sync/async and allocation choices, but
the intended boundaries are:

```rust
/// Raw transport: UART, TCP stream, WebSocket, HTTP body, in-process queue.
pub trait Transport {
    type Error;
    fn send(&mut self, bytes: &[u8]) -> Result<(), Self::Error>;
    fn receive(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error>;
}

/// Frames and validates messages on top of a transport.
pub trait SessionCodec {
    type Message;
    type Error;
    fn encode(&self, msg: &Self::Message, out: &mut [u8]) -> Result<usize, Self::Error>;
    fn decode(&self, bytes: &[u8]) -> Result<Self::Message, Self::Error>;
}

/// Semantic UI encoding/decoding for capable clients.
pub trait UiCodec {
    type UiState;
    type Patch;
    type Error;
    fn encode_snapshot(&self, state: &Self::UiState) -> Result<Self::Patch, Self::Error>;
}

/// Server-side rendering into device commands.
pub trait DisplayEncoder {
    type UiState;
    type DisplayList;
    type DisplayCapabilities;
    fn render_frame(
        &self,
        ui: &Self::UiState,
        target: &Self::DisplayCapabilities,
    ) -> Self::DisplayList;
}

/// Client-side rendering adapter.
pub trait Frontend {
    type Action;
    type Error;
    fn apply(&mut self, frame: &DisplayList) -> Result<(), Self::Error>;
    fn poll_action(&mut self) -> Result<Option<Self::Action>, Self::Error>;
}

/// Core authorization and state update hook.
pub trait ActionHandler {
    type Action;
    fn on_action(&mut self, action: Self::Action) -> Result<(), String>;
}
```

These traits are a design sketch, not committed APIs. In particular, the
protocol should support no-allocation or bounded-buffer decoders for embedded
clients, and should avoid `unsafe` parsing.

### 5.3 Capabilities and negotiation

Before UI updates flow, the client sends capabilities:

- protocol version range;
- frontend mode (semantic vs pre-rendered);
- screen width/height, color depth, rotation, palette;
- supported drawing commands/compression;
- input buttons/keys/touch/text support;
- maximum frame/payload size and transport MTU;
- optional application/session identity.

The core selects a compatible presentation profile and may adjust layout or
fall back to a simpler display mode. Unsupported clients get a clear protocol
error rather than malformed UI.

### 5.4 Framing, correctness, and recovery

All transports carry the same logical messages, with transport-specific
framing:

- **UART/serial:** length-prefixed frames with sync bytes, checksum/CRC,
  optional byte stuffing/COBS or SLIP; bounded reassembly; timeouts.
- **TCP:** length-prefixed binary frames; stream reassembly; keepalive.
- **HTTP:** JSON or binary request/response (short polling) and/or WebSocket
  for live state updates; stateless reconnect uses snapshot + sequence.
- **In-process:** direct typed message passing; no serialization required, but
  same semantics and tests.

Correctness rules:

- every decode is bounds-checked and length-limited;
- sequence numbers drop stale/duplicate patches;
- client can request a full snapshot (`Resync`) after loss;
- core remains authoritative; clients never mutate core state directly;
- timeouts and backpressure prevent a slow client from stalling the app when
  using per-client queues;
- authentication/encryption is an explicit transport policy; trusted UART/
  in-process links may start unauthenticated, while network transports should
  support TLS/application tokens before exposure.

## 6. Target client adapters

| Client | Presentation | Input | Notes |
|---|---|---|---|
| Native Sailfish/PC | semantic or pre-rendered | touch/swipe/keys | SDL2-native renderer implemented (`crates/quick-ui-renderer`) |
| Web/HTML | semantic JSON/WS, or canvas display stream | browser events | JS or Rust→WASM client |
| Android/iOS | semantic state | native touch/keys | Kotlin/Swift adapter; shared schema |
| Embedded display/MCU | pre-rendered display list over UART | buttons/keypad | no GUI toolkit needed; bounded/no_std-friendly |
| CLI/text | semantic text rendering | keyboard | useful for testing and accessibility |
| Remote test client | semantic/pre-rendered | simulated | protocol conformance tests |

## 7. Proposed workspace shape

This is the target direction, not a requirement for the first commit:

```text
quick-app/
  crates/
    quick-app-core/        # implemented: AppCore replicated state + architecture profiles
    quick-ui-bridge/       # implemented: protocol, session, HTTP/ANSI, mesh sync endpoints
    quick-ui-web/          # implemented: client-server HTML launcher (./do web)
    quick-ui-tui/          # implemented: client-server ANSI launcher (./do tui)
    quick-ui-mesh/         # implemented: node-node mesh HTML launcher (./do mesh)
    quick-ui-renderer/     # implemented: backend-neutral NativeHost loop/draw/font + SDL2 host (./do dev, RPM)
    quick-ui-compiler/     # implemented: .qui parser/validator/docs
    quick-ui-platform/     # implemented: SDL audio, Sailfish vibration/Maliit
    quick-app-protocol/    # planned: extracted shared typed protocol crate
    quick-app-renderer/    # planned: extracted scene/display-list renderer
  ui/                      # .qui screens for the sample app
  xtask/                   # ./do commands, including ./do new --arch
  ARCHITECTURE.md          # this document
```

The `xtask`/`./do` entry point, build-time `.qui` validation, shared typed
protocol state, tests, and template packaging are retained while the bridge
layers are introduced incrementally.

## 8. Safety model

Core principles:

- **Compile-time safety:** Rust core and Rust clients; `.qui` declarations
  validated at build time before running or packaging the app.
- **Single source of truth:** UI components, protocol messages, and
  serialization types are defined once and reused/generated for both sides.
- **Runtime validation:** protocol version, frame lengths, checksums, sequence
  numbers, capability limits, and text/field limits are checked on receive.
- **No dynamic code:** clients do not execute arbitrary code from the core;
  display commands are data executed by a fixed interpreter.
- **Bounded resources:** bounded frame/payload sizes, optional fixed buffers,
  no unbounded queue growth, explicit backpressure and timeouts.
- **Deterministic recovery:** snapshots plus patches/sequences allow a client
  to rejoin after disconnect or dropped UART bytes.
- **No hidden unsafe:** keep `unsafe` isolated in hardware/driver bindings
  (if any); protocol and UI logic stay safe Rust.

## 9. Data-flow examples

### 9.1 Embedded UART display

1. Core starts an app session and waits for a client hello/capabilities.
2. UART client reports resolution, color depth, available buttons, max frame.
3. Core selects pre-rendered mode.
4. On state/selection change, core builds a display list/delta frame and sends
   it with sequence + CRC.
5. Client checks the frame, applies draw commands to its display, and updates
   its local input mapping.
6. User presses a button; client sends `Good`, `Next`, `Prev`, `Bad`, or text
   input action.
7. Core validates the action against session state, updates app state, and
   emits the next UI state/display delta.

The client never needs to know `.qui` or the GUI library.

### 9.2 Web/HTML semantic client

1. Browser connects over WebSocket/HTTP and negotiates protocol version.
2. Core sends semantic UI snapshot and patches.
3. Browser renders components with HTML/CSS/JS (or WASM renderer) and sends
   normalized actions.
4. On disconnect, browser reconnects and requests a snapshot/resync.

### 9.3 Native in-process client

1. Frontend and core run in one Rust process with a direct loopback bridge.
2. Same messages/traits are used, but no serialization or network is required.
3. This keeps local behavior simple while sharing the architecture with remote
   clients.

### 9.4 Architecture profiles and mesh replication

A project created with `./do new <dir> --arch <profile>` records one of three
profiles in `template.toml`, while sharing the same `.qui` UI, compiler and
`quick-app-core` app state:

- **monolith** — `src/main.rs` owns `AppCore` and renders natively in-process.
- **client-server** — `quick-ui-web` / `quick-ui-tui` host a `Session` and
  serve state/action semantics to remote frontends (`./do web`, `./do tui`).
- **mesh (node-to-node)** — `quick-ui-mesh` runs the HTML bridge plus a peer
  sync loop. Each node exchanges `AppCore` snapshots over
  `GET /api/mesh/state` (and accepts `POST /api/mesh/merge`) and merges them
  with deterministic last-writer-wins stamps `(Lamport counter, node id)`.
  Concurrent writes converge without a central coordinator; UI settings changed
  on one node are reflected on the others.

## 10. Migration plan

1. **Fork baseline** (done): copy Quick UI template into `quick-app`; keep
   existing `.qui`, compiler, sample app, tests, and `./do` tooling working.
2. **First semantic bridge + HTML client** (done prototype): shared JSON
   protocol types and normalized actions in `quick-ui-bridge`, Rust menu
   session state machine, HTTP server, and matching HTML/CSS/JS frontend via
   `./do web`.
3. **Server-rendered ANSI terminal client** (done prototype): `./do tui`
   streams ANSI over telnet/raw TCP using the same session/action contract.
4. **Extract general protocol/session traits:** move from the HTTP/terminal
   prototypes to the transport/frontend traits and capability negotiation.
5. **Loopback/native path:** make the native app use the same action/state path
   as a client.
6. **TCP/HTTP/WebSocket adapters:** add framed TCP and stream adapters plus a
   small Rust/CLI test client.
7. **Pre-rendered display list:** implement a minimal command set and a
   renderer that can emit it; add a mock/UART-friendly client.
8. **Embedded UART demo/test:** simulate a serial MCU display with bounded
   buffers, CRC, reconnect/resync, and action input.
9. **Additional clients:** generated schema or JSON/WS frontend (already
   prototyped in HTML); optional WASM client later; Android/iOS adapters.
10. **SDL2-native renderer** (done): `crates/quick-ui-renderer` draws the shared
    `UiState` directly with SDL2, owns window/input/IME/audio/vibration glue via
    `crates/quick-ui-platform`, and is the default `./do dev` and RPM binary.
    The `.qui` compiler no longer generates toolkit code; `Session` interprets
    the validated program for every frontend.

## 11. Open questions to settle

- Keep `.qui` as the primary UI language and evolve the direct SDL2 renderer,
  or introduce a separate scene model before bridge work?
- Exact trait signatures and whether the core/client interfaces should be
  `no_std`/async-friendly from day one.
- Serialization stack per transport: JSON/HTTP vs postcard/CBOR/bincode/framed
  binary; canonical schema and version compatibility policy.
- Pre-rendered command set and font/glyph strategy for tiny displays.
- Input action set, text-edit delta format, and acceleration/hold semantics
  across transports.
- Multi-client fan-out: independent sessions vs shared authoritative UI;
  per-client capability profiles.
- Authentication/encryption requirements for TCP/HTTP/WebSocket; trusted UART
  assumptions.
- Display/transport performance targets (frame rate, latency, UART baud,
  maximum payload).
- How much of the current component library is semantic vs renderer-specific.

## 12. Relationship to Quick UI

Quick App starts as a fork of the Quick UI template and keeps its conventions:

- plain-line `.qui` UI language with compile-time validation;
- swipe-first monochrome interaction model;
- Rust backend with shared typed bridge state and build-time declaration
  validation;
- `./do` project commands and portable RPM/tooling.

The architectural addition is the **bridge + shared protocol boundary**, plus
the ability to serve both semantic and pre-rendered clients on any device and
transport.

## 13. Platform promise and bridge roadmap

### 13.1 The developer promise

The intended developer workflow is intentionally small: **write the core in
Rust and describe the UI in `.qui` files; the framework handles the rest.**
Target projects should expose the same UI through commands such as:

```sh
./do dev          # run natively on PC (native Linux: done)
./do rpm deploy   # run natively on Sailfish OS (done in the published template)
./do web          # build/serve the web frontend and print the connection address
```

The new Quick App bridge version is **not published yet**; the only published
release so far is the Sailfish OS template (`v0.5.0`). The HTML bridge (`./do
web`) is the current prototype in this fork.

### 13.2 Bridge roadmap

| Target | Command / transport | Current status |
|---|---|---|
| Sailfish OS native | `./do rpm deploy` / Sailfish template | done (published template) |
| Native Linux / PC | `./do dev` | done (native baseline) |
| Web browser | `./do web` / HTTP semantic bridge + HTML | done prototype |
| Terminal / CLI | `./do tui` / ANSI over telnet or raw TCP | done prototype (server-rendered) |
| Embedded via UART | framed serial / pre-rendered display list | planned |
| Embedded via MQTT | MQTT topics/payloads using shared protocol | planned |
| Embedded via MODBUS | MODBUS register/coil mapping or framed payload | planned |
| Mobile iOS | native iOS frontend adapter | planned |
| Mobile Android | native Android frontend adapter | planned |
| Native Windows | native Windows frontend adapter | planned |
| Native macOS | native macOS frontend adapter | planned |

Any platform that can exchange the shared typed protocol and run (or host) a
frontend adapter can become a client. Capable clients use semantic mode;
resource-constrained embedded clients can use pre-rendered display-list mode
with only a small interpreter and input scanner.

For fun — and to illustrate that the bridge boundary is open-ended — even a
**FAX** or **regular postal mail** backend could be imagined, sending rendered
UI pages out through a very slow, very retro transport. 😄

### 13.3 Bridge conformance tests and progress back-propagation

The framework is designed to be self-complete: components and protocol
features are defined once, and each bridge is checked against the same feature
contract. Bridge conformance tests are intended to verify whether a target
backend implements the features defined by Qui Framework. When a bridge is
added — by a developer or with AI assistance — failing conformance tests show
exactly which capabilities are missing or incomplete, giving both developer
and AI a measurable progress signal that back-propagates through the framework
tests. Because the component set is compact, the remaining work for a bridge
is bounded and explainable rather than open-ended.

## 13. Native host boundary

The native frontend is split into a backend-neutral loop and host adapter:

- `quick-ui-renderer::native` owns `NativeHost`, `NativeOptions`, normalized
  `NativeEvent`/`NativeKey` input, swipe recognition, text editing, Maliit IME
  events, audio/vibration sync, frame pacing and `run_with_host`. Hosts deliver
  pointer coordinates as window-normalized `0..1` values (independent of UI
  scale); swipe recognition captures the logical surface size and UI scale on
  pointer-down and multiplies them, cancelling layout scale so swipe intensity
  stays constant in physical/base distance at every UI scale. A UI-scale change
  during an active drag cannot jump coordinates or alter intensity; the next
  gesture uses the new layout size.
- `quick-ui-renderer::sdl` is one `NativeHost` implementation: SDL2 window,
  event polling, antialiased atlas textures and `SDL_Renderer` canvas.
- `quick-ui-renderer::draw` and `font` are backend-neutral. Any replacement
  host (Wayland/GLES, framebuffer, mobile surface) supplies its own window,
  event source, `Canvas` and presentation while reusing the shared `Session`,
  `UiState`, layout, font atlas and interaction loop.

SDL audio still lives in `quick-ui-platform`; replacing SDL2 end-to-end only
requires an alternative audio provider alongside a new `NativeHost`.
