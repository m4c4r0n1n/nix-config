// ==UserScript==
// @name         Space Play
// @namespace    chrome
// @version      1.0
// @description  Space always plays or pauses the video.
// @match        *://*/*
// @run-at       document-start
// @inject-into  content
// @grant        none
// ==/UserScript==

const typingInputs = new Set(["button", "checkbox", "radio", "range", "submit", "reset", "image", "color", "file"]);

function isTyping(el) {
  if (!el) return false;
  if (el.isContentEditable) return true;
  const tag = el.tagName;
  if (tag === "TEXTAREA" || tag === "SELECT") return true;
  return tag === "INPUT" && !typingInputs.has(el.type);
}

function allMedia(root, out) {
  for (const m of root.querySelectorAll("video, audio")) out.push(m);
  for (const el of root.querySelectorAll("*")) {
    if (el.shadowRoot) allMedia(el.shadowRoot, out);
  }
  return out;
}

function pickMedia() {
  const media = allMedia(document, []).filter(m => m.readyState > 0 || m.currentSrc);
  const playing = media.find(m => !m.paused && !m.ended);
  if (playing) return playing;
  let best = null;
  let bestArea = 0;
  for (const m of media) {
    const r = m.getBoundingClientRect();
    const area = r.width * r.height;
    if (area > bestArea || (!best && m.tagName === "AUDIO")) {
      best = m;
      bestArea = area;
    }
  }
  return best;
}

let held = false;

function block(e) {
  e.preventDefault();
  e.stopImmediatePropagation();
}

window.addEventListener("keydown", e => {
  if (e.code !== "Space" || e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
  if (isTyping(e.composedPath()[0])) return;
  if (e.repeat) {
    if (held) block(e);
    return;
  }
  const media = pickMedia();
  if (!media) return;
  held = true;
  block(e);
  if (media.paused || media.ended) media.play();
  else media.pause();
}, true);

// Firefox clicks a focused button on keyup, so the keyup must not reach it either.
for (const type of ["keypress", "keyup"]) {
  window.addEventListener(type, e => {
    if (e.code !== "Space" || !held) return;
    block(e);
    if (type === "keyup") held = false;
  }, true);
}
