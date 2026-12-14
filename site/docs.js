// SPDX-License-Identifier: GPL-3.0-or-later
// The documentation pages: copy buttons, the screenshot viewer, the page
// menu on phones and the current section in the sidebar.
"use strict";

for (const btn of document.querySelectorAll(".code__copy")) {
  btn.addEventListener("click", async () => {
    const text = btn.parentElement.querySelector("pre").innerText;
    try { await navigator.clipboard.writeText(text); btn.textContent = "COPIED"; }
    catch { btn.textContent = "SELECT"; }
    setTimeout(() => { btn.textContent = "COPY"; }, 1400);
  });
}

const box = document.getElementById("lightbox");
if (box) {
  const zooms = [...document.querySelectorAll(".docshot .zoom")];
  let at = 0;
  const show = (i) => {
    at = (i + zooms.length) % zooms.length;
    const img = zooms[at].querySelector("img");
    box.querySelector("img").src = img.src;
    box.querySelector("img").alt = img.alt;
    box.querySelector("figcaption").textContent = img.alt;
  };
  zooms.forEach((z, i) => z.addEventListener("click", () => { show(i); box.showModal(); }));
  box.querySelector(".lightbox__close").addEventListener("click", () => box.close());
  box.addEventListener("click", (e) => { if (e.target === box) box.close(); });
  box.addEventListener("keydown", (e) => {
    if (e.key === "ArrowRight") show(at + 1);
    if (e.key === "ArrowLeft") show(at - 1);
  });
}

const menu = document.querySelector(".status__menu");
const nav = document.getElementById("docnav");
if (menu && nav) {
  menu.addEventListener("click", () => {
    const open = nav.classList.toggle("open");
    menu.setAttribute("aria-expanded", String(open));
  });
  nav.addEventListener("click", (e) => {
    if (e.target.closest("a")) { nav.classList.remove("open"); menu.setAttribute("aria-expanded", "false"); }
  });
}

const links = new Map([...document.querySelectorAll(".docnav li ol a")].map((a) => [a.hash.slice(1), a]));
if (links.size && "IntersectionObserver" in window) {
  const seen = new Set();
  const obs = new IntersectionObserver((entries) => {
    for (const e of entries) e.isIntersecting ? seen.add(e.target.id) : seen.delete(e.target.id);
    const first = [...links.keys()].find((id) => seen.has(id));
    if (first) for (const [id, a] of links) a.classList.toggle("on", id === first);
  }, { rootMargin: "-70px 0px -60% 0px" });
  for (const id of links.keys()) { const h = document.getElementById(id); if (h) obs.observe(h); }
}
