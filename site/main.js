// SPDX-License-Identifier: GPL-3.0-or-later
// JUNC landing page: dot-matrix icons, a boot log, an oscilloscope, level
// meters, the typing terminal, the gallery and key clicks (off until asked).
"use strict";

const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const esc = (s) => s.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" }[c]));

/* ── Dot-matrix icons: 8×8 bitmaps as LCD dots, unlit dots faintly shown ── */
const ICONS = {
  wave:   ["........", "..#.....", ".#.#....", "#...#...", "....#..#", ".....#.#", "......#.", "........"],
  loop:   ["..####..", ".#....#.", "#.......", "#.....#.", "#....###", "#.......", ".#....#.", "..####.."],
  power:  ["...#....", ".#.#.#..", "#..#..#.", "#..#..#.", "#.....#.", "#.....#.", ".#...#..", "..###..."],
  mic:    ["..###...", "..###...", "..###...", "..###...", "#.###.#.", ".#...#..", "..###...", "...#...."],
  jack:   ["...#....", "..###...", "..###...", "..###...", ".#####..", ".#####..", "..###...", "..###..."],
  tag:    ["####....", "#...#...", "#.#..#..", "#....#..", ".#....#.", "..#...#.", "...#.#..", "....#..."],
  idle:   ["........", "######..", "....#...", "...#....", "..#..###", ".#....#.", "######..", ".....###"],
  prompt: ["........", "#.......", ".#......", "..#.....", ".#......", "#...###.", "........", "........"],
  window: ["########", "#.#.#..#", "########", "#......#", "#......#", "#......#", "#......#", "########"],
};
for (const el of document.querySelectorAll("i.dot[data-icon]")) {
  const rows = ICONS[el.dataset.icon];
  if (!rows) continue;
  let dots = "";
  rows.forEach((row, y) => [...row].forEach((c, x) => {
    dots += `<circle cx="${x + 0.5}" cy="${y + 0.5}" r="0.38"${c === "#" ? "" : ' class="off"'}/>`;
  }));
  el.innerHTML = `<svg viewBox="0 0 8 8" fill="currentColor" aria-hidden="true">${dots}</svg>`;
}

/* ── Key clicks (Web Audio), off by default ── */
let audio = null;
let clicksOn = false;
const clicksBtn = document.getElementById("clicks");
function click(strength = 1) {
  if (!clicksOn) return;
  audio ??= new AudioContext();
  // A short filtered noise burst: a mechanical key, not a game.
  const len = 0.018;
  const buf = audio.createBuffer(1, Math.ceil(audio.sampleRate * len), audio.sampleRate);
  const d = buf.getChannelData(0);
  for (let i = 0; i < d.length; i++) d[i] = (Math.random() * 2 - 1) * (1 - i / d.length) ** 3;
  const src = audio.createBufferSource();
  src.buffer = buf;
  const f = audio.createBiquadFilter();
  f.type = "bandpass";
  f.frequency.value = 2400 + Math.random() * 800;
  const g = audio.createGain();
  g.gain.value = 0.35 * strength;
  src.connect(f).connect(g).connect(audio.destination);
  src.start();
}
clicksBtn.addEventListener("click", () => {
  clicksOn = !clicksOn;
  clicksBtn.setAttribute("aria-pressed", String(clicksOn));
  clicksBtn.querySelector("b").textContent = clicksOn ? "on" : "off";
  click();
});
document.addEventListener("click", (e) => {
  if (e.target instanceof Element && e.target.closest("[data-click]")) click();
});

/* ── Boot log ── */
const BOOT = [
  ["d", "juncd 1.0.0 · PipeWire 1.6 · WirePlumber 0.5"],
  ["", "connecting to pipewire-0 ..... "], ["ok", "OK"],
  ["", "\nloading junctions.toml ....... "], ["ok", "3 Junctions"],
  ["", "\nrouting ...................... "], ["ok", "12 links, 7 ms"],
  ["", "\nidle: 0 wakeups/s"],
];
const boot = document.getElementById("boot");
async function runBoot() {
  let html = "";
  for (const [k, t] of BOOT) {
    if (k === "ok" || k === "d") {
      html += `<span class="${k}">${esc(t)}</span>${k === "d" ? "\n" : ""}`;
      boot.innerHTML = html;
      await sleep(k === "d" ? 200 : 260);
    } else {
      for (let i = 1; i <= t.length; i++) {
        boot.innerHTML = html + esc(t.slice(0, i));
        if (i % 3 === 0) await sleep(12);
      }
      html += esc(t);
    }
  }
}
if (reduced) {
  boot.innerHTML = BOOT.map(([k, t]) => (k ? `<span class="${k}">${esc(t)}</span>${k === "d" ? "\n" : ""}` : esc(t))).join("");
} else {
  runBoot();
}

/* ── Oscilloscope and level meters ── */
const scope = document.getElementById("scope");
const ctx = scope && scope.getContext("2d");
const bars = [...document.querySelectorAll(".vu i")];
let t = 0;
function drawScope() {
  if (!ctx) return;
  const w = scope.width, h = scope.height;
  ctx.fillStyle = "rgba(13, 26, 16, 0.55)";
  ctx.fillRect(0, 0, w, h);
  ctx.strokeStyle = "#9dffb0";
  ctx.shadowColor = "#9dffb0";
  ctx.shadowBlur = 6;
  ctx.lineWidth = 1.6;
  ctx.beginPath();
  for (let x = 0; x <= w; x += 2) {
    const p = x / w * Math.PI * 2;
    const y = h / 2
      + Math.sin(p * 3 + t) * h * 0.22
      + Math.sin(p * 7.3 - t * 1.7) * h * 0.08
      + Math.sin(p * 17 + t * 3.1) * h * 0.03;
    x ? ctx.lineTo(x, y) : ctx.moveTo(x, y);
  }
  ctx.stroke();
  ctx.shadowBlur = 0;
}
const levels = bars.map(() => 0.2);
// The unit's stereo meters: 18 segments each, green, amber, red at the top.
const SEGS = 18;
const ledbars = [...document.querySelectorAll(".ledbar")].map((bar) => {
  for (let i = 0; i < SEGS; i++) {
    const seg = document.createElement("i");
    if (i >= SEGS - 2) seg.className = "r"; else if (i >= SEGS - 6) seg.className = "y";
    bar.append(seg);
  }
  return { segs: [...bar.children], level: 0, peak: 0, hold: 0 };
});
function drawMeters() {
  ledbars.forEach((m, ch) => {
    const target = 0.45 + 0.3 * Math.sin(t * 1.3 + ch * 0.6) * Math.sin(t * 0.45 + ch)
      + 0.22 * Math.abs(Math.sin(t * 4.1 + ch * 1.7)) + (Math.random() - 0.5) * 0.08;
    m.level += (Math.max(0, Math.min(1, target)) - m.level) * 0.35;
    const n = Math.round(m.level * SEGS);
    if (n >= m.peak) { m.peak = n; m.hold = 30; } else if (--m.hold <= 0) m.peak = Math.max(0, m.peak - 1);
    m.segs.forEach((seg, i) => seg.classList.toggle("lit", i < n || i === m.peak - 1));
  });
}
function frame() {
  t += 0.05;
  drawScope();
  drawMeters();
  bars.forEach((b, i) => {
    const target = 0.25 + 0.55 * Math.abs(Math.sin(t * 0.9 + i * 0.7) * Math.sin(t * 0.37 + i));
    levels[i] += (target - levels[i]) * 0.25;
    b.style.transform = `scaleY(${levels[i].toFixed(3)})`;
  });
  requestAnimationFrame(frame);
}
if (reduced) {
  drawScope();
  ledbars.forEach((m) => m.segs.forEach((seg, i) => seg.classList.toggle("lit", i < 11)));
  bars.forEach((b, i) => { b.style.transform = `scaleY(${0.3 + (i % 5) * 0.1})`; });
} else {
  requestAnimationFrame(frame);
}

/* ── The typing terminal ── */
const SCRIPT = [
  ["cmd", 'junc create junction "Zoom Mic"'],
  ["out", "Created Zoom Mic (zoom-mic)."],
  ["cmd", 'junc input add "Zoom Mic" --app spotify'],
  ["out", "Added Input spotify to Zoom Mic."],
  ["cmd", 'junc default "Zoom Mic" --as input'],
  ["out", "Zoom Mic is now the default input."],
  ["cmd", "junc list"],
  ["hd",  "NAME      ID        STATUS  INPUTS  DEFAULT"],
  ["out", "Zoom Mic  zoom-mic  active  2/2     input"],
  ["cmd", "junc doctor"],
  ["ok",  "✓ pipewire        running 1.6.12"],
  ["ok",  "✓ wireplumber     running"],
  ["ok",  "✓ pipewire-pulse  running"],
  ["ok",  "✓ clock           48000 Hz, quantum 1024 (21.3 ms)"],
  ["ok",  "✓ juncd           running, connected to PipeWire"],
];
const term = document.getElementById("term");
const prompt = '<span class="p">$ </span>';
function renderAll() {
  term.innerHTML = SCRIPT.map(([k, s]) =>
    k === "cmd" ? `${prompt}<span class="cmd">${esc(s)}</span>` : `<span class="${k}">${esc(s)}</span>`
  ).join("\n") + `\n${prompt}<span class="cursor">_</span>`;
}
async function typeLoop() {
  for (;;) {
    let html = "";
    for (const [k, s] of SCRIPT) {
      if (k === "cmd") {
        html += prompt;
        for (let i = 1; i <= s.length; i++) {
          term.innerHTML = `${html}<span class="cmd">${esc(s.slice(0, i))}</span><span class="cursor">_</span>`;
          click(0.4);
          await sleep(30 + Math.random() * 45);
        }
        html += `<span class="cmd">${esc(s)}</span>\n`;
        await sleep(260);
      } else {
        html += `<span class="${k}">${esc(s)}</span>\n`;
        term.innerHTML = html + '<span class="cursor">_</span>';
        await sleep(k === "ok" ? 110 : 180);
      }
    }
    term.innerHTML = `${html}${prompt}<span class="cursor">_</span>`;
    await sleep(5200);
  }
}
if (reduced) {
  renderAll();
} else {
  const io = new IntersectionObserver((es) => {
    if (es.some((e) => e.isIntersecting)) { io.disconnect(); typeLoop(); }
  }, { threshold: 0.3 });
  term.innerHTML = `${prompt}<span class="cursor">_</span>`;
  io.observe(term);
}

/* ── Copy button ── */
const toast = document.getElementById("toast");
let toastTimer;
function say(text) {
  toast.textContent = text;
  toast.classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toast.classList.remove("show"), 2000);
}
document.querySelectorAll("[data-copy]").forEach((b) => b.addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText(document.getElementById(b.dataset.copy).textContent);
    say("copied");
  } catch {
    say("select and copy by hand");
  }
}));

/* ── Gallery lightbox ── */
const box = document.getElementById("lightbox");
const shots = [...document.querySelectorAll(".shot")];
const boxImg = box.querySelector("img");
const boxCap = box.querySelector("figcaption");
let at = 0;
function show(i) {
  at = (i + shots.length) % shots.length;
  const img = shots[at].querySelector("img");
  boxImg.src = img.src;
  boxImg.alt = img.alt;
  boxCap.textContent = `${at + 1}/${shots.length} · ${img.alt}`;
}
shots.forEach((s, i) => s.addEventListener("click", () => { show(i); box.showModal(); }));
box.querySelector(".prev").addEventListener("click", () => { show(at - 1); click(); });
box.querySelector(".next").addEventListener("click", () => { show(at + 1); click(); });
box.querySelector(".lightbox__close").addEventListener("click", () => box.close());
box.addEventListener("click", (e) => { if (e.target === box) box.close(); });
box.addEventListener("keydown", (e) => {
  if (e.key === "ArrowLeft") show(at - 1);
  if (e.key === "ArrowRight") show(at + 1);
});
