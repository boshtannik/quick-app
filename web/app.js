"use strict";

const root = document.getElementById("root");
const SWIPE_STEP = 24;
const HORIZONTAL = "horizontal";
const VERTICAL = "vertical";

let state = null;
let pending = Promise.resolve();
let swipe = {
  tracking: false,
  pointerId: null,
  startX: 0,
  startY: 0,
  horizontal: false,
  vertical: false,
  lastSteps: 0,
  step: SWIPE_STEP,
};

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function row(className, item) {
  const node = el("div", className);
  if (item && item.selected) node.classList.add("selected");
  return node;
}

function addDot(parent) {
  parent.append(el("span", "dot"));
}

function ratio(value, minimum, maximum) {
  if (!(maximum > minimum)) return 0;
  return Math.max(0, Math.min(1, (value - minimum) / (maximum - minimum)));
}

function uiScale() {
  const scale = state && Number.isFinite(state.ui_scale) ? state.ui_scale : 1;
  return scale > 0 ? scale : 1;
}

function swipeStep() {
  return SWIPE_STEP * uiScale();
}

function renderBarRow(item) {
  const node = el("div", "bar-head");
  node.append(el("span", "bar-label", item.label));
  const value =
    item.kind === "progress"
      ? `${Math.round(item.value)}${item.unit}`
      : `${Math.round(item.value)}`;
  node.append(el("span", "bar-value", value));
  return node;
}

function renderTrack(item) {
  const track = el("div", "track");
  track.append(el("div", "track-bg"));
  const fill = el("div", "track-fill");
  fill.style.width = `${ratio(item.value, item.minimum, item.maximum) * 100}%`;
  track.append(fill);
  return track;
}

function renderSlider(item) {
  const node = row("slider-row", item);
  node.append(renderBarRow(item));
  node.append(renderTrack(item));
  return node;
}

function renderInput(item) {
  const classes = [
    "input-row",
    item.multiline ? "multiline" : "single",
    `style-${item.style}`,
  ];
  if (item.invert_on_selected) classes.push("invert");
  const node = row(classes.join(" "), item);
  node.append(el("div", "input-label", item.label));

  const box = el("div", "input-box");
  if (state.editing_id === item.id) {
    const editor = item.multiline
      ? document.createElement("textarea")
      : document.createElement("input");
    editor.className = "input-edit";
    if (!item.multiline) editor.type = "text";
    if (item.numeric) editor.inputMode = "numeric";
    editor.autocomplete = "off";
    editor.autocapitalize = "off";
    editor.spellcheck = false;
    editor.value = item.text;
    editor.placeholder = item.placeholder;
    if (item.max_length > 0) editor.maxLength = item.max_length;
    editor.addEventListener("input", () => {
      let value = editor.value;
      if (item.numeric) value = value.replace(/[^0-9]/g, "");
      if (item.max_length > 0) {
        const chars = Array.from(value);
        if (chars.length > item.max_length) {
          value = chars.slice(0, item.max_length).join("");
        }
      }
      if (editor.value !== value) editor.value = value;
      send(
        { action: "text_edit", id: item.id, text: value },
        { suppressRender: true }
      );
    });
    box.append(editor);
  } else {
    const display = el("div", "input-display");
    if (item.text !== "") {
      display.textContent = item.text;
    } else {
      display.textContent = item.placeholder;
      if (item.placeholder !== "") display.classList.add("placeholder");
    }
    box.append(display);
  }
  node.append(box);
  return node;
}

function renderItem(item) {
  switch (item.kind) {
    case "header":
      return el("div", "title", item.text);
    case "label":
      return el("div", "label", item.text);
    case "action": {
      const node = row("row", item);
      node.append(el("span", "row-label", item.label));
      if (item.submenu) addDot(node);
      return node;
    }
    case "toggle": {
      const node = row("row", item);
      node.append(el("span", "row-label", item.label));
      node.append(el("span", "toggle-state", item.checked ? "ON" : "OFF"));
      return node;
    }
    case "slider":
      return renderSlider(item);
    case "progress": {
      const node = el("div", "progress-row");
      node.append(renderBarRow(item));
      node.append(renderTrack(item));
      return node;
    }
    case "input":
      return renderInput(item);
    case "choice":
    case "multi":
    case "time":
    case "date": {
      const node = row("row", item);
      node.append(el("span", "row-label", item.label));
      node.append(el("span", "row-value", item.value_text));
      addDot(node);
      return node;
    }
    case "color": {
      const node = row("row", item);
      node.append(el("span", "row-label", item.label));
      const swatch = el("span", "swatch");
      swatch.style.background = `rgb(${item.red}, ${item.green}, ${item.blue})`;
      node.append(swatch);
      return node;
    }
    default:
      return el("div");
  }
}

function renderItems(items) {
  const content = el("div", "content");
  for (const item of items) content.append(renderItem(item));
  root.append(content);
  centerSelected();
}

function centerSelected() {
  const content = root.querySelector(".content");
  if (!content) return;
  const selected = content.querySelector(".selected");
  if (!selected) return;
  const viewportHeight = root.clientHeight;
  const contentHeight = content.offsetHeight;
  if (contentHeight <= viewportHeight) return;
  const selectedTop = selected.offsetTop;
  const selectedHeight = selected.offsetHeight;
  const desired = Math.max(
    0,
    Math.min(
      contentHeight - viewportHeight,
      selectedTop - (viewportHeight - selectedHeight) / 2
    )
  );
  content.style.transform = `translateY(${-desired}px)`;
}

function pad2(value) {
  return String(value).padStart(2, "0");
}

function pickerBox(text, active, extraClass) {
  const box = el("div", `picker-box${extraClass ? ` ${extraClass}` : ""}`, text);
  if (active) box.classList.add("active");
  return box;
}

function renderPicker(overlay) {
  switch (overlay.kind) {
    case "slider": {
      const node = el("div", "overlay picker-overlay");
      node.append(
        renderSlider({
          kind: "slider",
          label: overlay.label,
          value: overlay.value,
          minimum: overlay.minimum,
          maximum: overlay.maximum,
          selected: true,
        })
      );
      return node;
    }
    case "choice": {
      const node = el("div", "overlay");
      node.append(el("div", "title", overlay.label));
      for (const option of overlay.options) {
        const item = row("row", { selected: option.selected });
        item.append(el("span", "row-label", option.label));
        if (option.current) addDot(item);
        node.append(item);
      }
      return node;
    }
    case "multi": {
      const node = el("div", "overlay");
      node.append(el("div", "title", overlay.label));
      for (const option of overlay.options) {
        const item = row("row", { selected: option.selected });
        item.append(el("span", "row-label", option.label));
        item.append(el("span", "toggle-state", option.checked ? "ON" : "OFF"));
        node.append(item);
      }
      return node;
    }
    case "time": {
      const node = el("div", "overlay picker-overlay");
      const picker = el("div", "picker time");
      picker.append(el("span", "picker-label", overlay.label));
      picker.append(pickerBox(pad2(overlay.hour), overlay.active_field === 0));
      picker.append(el("span", "picker-sep", ":"));
      picker.append(pickerBox(pad2(overlay.minute), overlay.active_field === 1));
      node.append(picker);
      return node;
    }
    case "date": {
      const node = el("div", "overlay picker-overlay");
      const picker = el("div", "picker date");
      picker.append(el("span", "picker-label", overlay.label));
      picker.append(
        pickerBox(String(overlay.year), overlay.active_field === 0, "year")
      );
      picker.append(el("span", "picker-sep", "-"));
      picker.append(pickerBox(pad2(overlay.month), overlay.active_field === 1));
      picker.append(el("span", "picker-sep", "-"));
      picker.append(pickerBox(pad2(overlay.day), overlay.active_field === 2));
      node.append(picker);
      return node;
    }
    default:
      return el("div", "overlay");
  }
}

function renderOverlay(overlay) {
  let node;
  if (overlay.kind === "color") {
    node = el("div", "overlay picker-overlay");
    const picker = el("div", "picker color");
    picker.append(el("span", "picker-label", overlay.label));
    const swatch = el("span", "picker-swatch");
    swatch.style.background = `rgb(${overlay.red}, ${overlay.green}, ${overlay.blue})`;
    picker.append(swatch);
    picker.append(pickerBox(String(overlay.red), overlay.active_field === 0));
    picker.append(pickerBox(String(overlay.green), overlay.active_field === 1));
    picker.append(pickerBox(String(overlay.blue), overlay.active_field === 2));
    node.append(picker);
  } else {
    node = renderPicker(overlay);
  }
  root.append(node);
}

function focusEditor() {
  if (!state || !state.editing_id) return;
  const editor = root.querySelector(".input-edit");
  if (!editor) return;
  try {
    editor.focus({ preventScroll: true });
    const end = editor.value.length;
    if (typeof editor.setSelectionRange === "function") {
      editor.setSelectionRange(end, end);
    }
  } catch (_) {
    // Ignore focus/selection restrictions in headless or unusual browsers.
  }
}

function render() {
  if (!state) return;
  document.documentElement.dataset.inverted = state.inverted ? "true" : "false";
  document.documentElement.style.setProperty("--ui-scale", String(uiScale()));
  root.textContent = "";
  if (state.quit) {
    root.append(
      el(
        "div",
        "quit",
        "Application quit. Restart the HTML bridge with ./do web."
      )
    );
    return;
  }
  if (state.overlay) renderOverlay(state.overlay);
  else renderItems(state.items);
  if (state.show_back_dot) root.append(el("div", "back-dot"));
  focusEditor();
}

let audioContext = null;
let audioBuffers = {};
const SOUND_URLS = {
  select: "/sounds/select.wav",
  good_action: "/sounds/good_action.wav",
  bad_action: "/sounds/bad_action.wav",
  error: "/sounds/error.wav",
};

function ensureAudio() {
  if (audioContext) return;
  const Context = window.AudioContext || window.webkitAudioContext;
  if (!Context) return;
  try {
    audioContext = new Context();
  } catch (_) {
    audioContext = null;
    return;
  }
  Promise.all(
    Object.entries(SOUND_URLS).map(async ([name, url]) => {
      const response = await fetch(url);
      if (!response.ok) return;
      const data = await response.arrayBuffer();
      audioBuffers[name] = await audioContext.decodeAudioData(data);
    })
  ).catch(() => {});
}

function unlockAudio() {
  ensureAudio();
  if (audioContext && audioContext.state === "suspended") {
    audioContext.resume().catch(() => {});
  }
}

function playSound(cue) {
  if (!audioContext || !audioBuffers[cue.name]) return;
  const source = audioContext.createBufferSource();
  const gain = audioContext.createGain();
  source.buffer = audioBuffers[cue.name];
  gain.gain.value = Math.max(0, Math.min(1, cue.volume));
  source.connect(gain);
  gain.connect(audioContext.destination);
  source.start();
}

function applyResult(result, options) {
  state = result.state;
  if (result.sound) playSound(result.sound);
  if (result.vibrate && typeof navigator.vibrate === "function") {
    try {
      navigator.vibrate(10);
    } catch (_) {
      // Vibration is optional in browser clients.
    }
  }
  if (!options.suppressRender) render();
}

function send(action, options = {}) {
  pending = pending.then(async () => {
    try {
      const response = await fetch("/api/action", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(action),
      });
      if (!response.ok) {
        throw new Error(await response.text());
      }
      applyResult(await response.json(), options);
    } catch (error) {
      console.error("bridge action failed", action, error);
    }
  });
  return pending;
}

window.addEventListener("keydown", (event) => {
  if (event.ctrlKey || event.metaKey || event.altKey) return;
  if (!state || state.quit) return;
  if (state.editing_id) {
    if (event.key === "Escape") {
      event.preventDefault();
      send({ action: "bad" });
    }
    return;
  }
  switch (event.key) {
    case "ArrowRight":
    case "Enter":
    case "l":
      event.preventDefault();
      send({ action: "good" });
      break;
    case "ArrowLeft":
    case "Escape":
    case "Backspace":
    case "h":
      event.preventDefault();
      send({ action: "bad" });
      break;
    case "ArrowDown":
    case "j":
      event.preventDefault();
      send({ action: "select_by", delta: 1 });
      break;
    case "ArrowUp":
    case "k":
      event.preventDefault();
      send({ action: "select_by", delta: -1 });
      break;
    default:
      break;
  }
});

root.addEventListener("pointerdown", (event) => {
  if (!state || state.quit || state.editing_id) return;
  if (event.pointerType === "mouse" && event.button !== 0) return;
  if (event.target.closest("input, textarea")) return;
  swipe = {
    tracking: true,
    pointerId: event.pointerId,
    startX: event.clientX,
    startY: event.clientY,
    horizontal: false,
    vertical: false,
    lastSteps: 0,
    // Freeze the physical step threshold for this gesture so changing UI
    // scale mid-swipe cannot alter swipe intensity.
    step: swipeStep(),
  };
  try {
    root.setPointerCapture(event.pointerId);
  } catch (_) {
    // Pointer capture is best-effort; window-level movement still works.
  }
});

root.addEventListener("pointermove", (event) => {
  if (!swipe.tracking || event.pointerId !== swipe.pointerId) return;
  const dx = event.clientX - swipe.startX;
  const dy = event.clientY - swipe.startY;
  const step = swipe.step;
  if (!swipe.horizontal && !swipe.vertical) {
    if (Math.abs(dx) >= step || Math.abs(dy) >= step) {
      if (Math.abs(dx) >= Math.abs(dy)) swipe.horizontal = true;
      else swipe.vertical = true;
    }
  }
  if (swipe.vertical) {
    const magnitude = Math.floor(Math.abs(dy) / step);
    const signedSteps = dy >= 0 ? magnitude : -magnitude;
    if (signedSteps !== swipe.lastSteps) {
      const delta = signedSteps - swipe.lastSteps;
      swipe.lastSteps = signedSteps;
      if (delta !== 0) send({ action: "select_by", delta });
    }
  }
});

function finishSwipe(event, cancelled) {
  if (!swipe.tracking || event.pointerId !== swipe.pointerId) return;
  swipe.tracking = false;
  if (cancelled) return;
  if (swipe.horizontal) {
    const dx = event.clientX - swipe.startX;
    if (Math.abs(dx) >= swipe.step) {
      send({ action: dx > 0 ? "good" : "bad" });
    }
  }
}

root.addEventListener("pointerup", (event) => finishSwipe(event, false));
root.addEventListener("pointercancel", (event) => finishSwipe(event, true));

window.addEventListener("pointerdown", unlockAudio);
window.addEventListener("keydown", unlockAudio);

async function start() {
  ensureAudio();
  try {
    const response = await fetch("/api/state");
    if (!response.ok) throw new Error(await response.text());
    state = await response.json();
    render();
  } catch (error) {
    root.textContent = `HTML client bridge unavailable: ${error}`;
  }
}

start();
