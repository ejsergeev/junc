#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Render the manual, the recipes and the references into site/docs/.

The Markdown files in the repository stay the source; this turns them into
static pages for GitHub Pages, with screenshots from tests/golden/gui placed
next to the text they show. Only the Markdown these files use is handled:
headings, paragraphs, lists (nested), fenced code, tables, inline code,
bold, emphasis, links and autolinks.

Usage: scripts/site/build-docs.py            (writes site/docs/*.html)
"""

import html
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = os.path.join(ROOT, "site", "docs")
REPO = "https://github.com/ejsergeev/junc"

# slug, nav title, source, one-line summary
PAGES = [
    ("manual", "Manual", "docs/manual.md", "The desktop app and the junc command, from the first start."),
    ("recipes", "Recipes", "skill/junc/recipes.md", "Common setups, as config and as commands."),
    ("config", "Config file", "skill/junc/junctions.md", "The junctions.toml format: Junctions, Inputs, links, Cables."),
    ("presets", "Templates & presets", "skill/junc/presets.md", "Ready-made setups, and sharing one as a file."),
    ("devices", "Apps & devices", "skill/junc/devices.md", "How JUNC finds apps and devices, and what their status means."),
    ("defaults", "Default devices", "skill/junc/defaults.md", "A Junction as the system default input or output."),
    ("troubleshooting", "Troubleshooting", "skill/junc/troubleshooting.md", "What to check when audio does not go where you expect."),
    ("reference", "CLI reference", "skill/junc/reference.md", "Every command, flag, error code and exit code."),
    ("dbus", "D-Bus API", "docs/dbus.md", "io.github.ejsergeev.Junc1 for other programs."),
    ("compatibility", "Compatibility", "docs/compatibility.md", "Distributions, PipeWire versions and hardware it was tested on."),
]
SKILL_NOTE = ("This page is also part of the agent skill that ships with JUNC, "
              "so it sometimes speaks to an AI agent; “the user” is you.")

# Screenshots: (page, text the block after which they go, [(image, caption)])
FIGURES = [
    ("manual", "Open **JUNC** from the app launcher", [("onboardCheck", "First start checks the pieces JUNC needs and says what to install.")]),
    ("manual", "Pick what the template asks for", [
        ("onboardTemplates", "Pick a starting point."),
        ("templateSlots", "A template asks for what it needs: here a mic and an app.")]),
    ("manual", "The sidebar lists your Junctions and Cables", [("default", "A Junction: Inputs on the left, the Bus in the middle, Listen on the right.")]),
    ("manual", "- **Inputs**, with **+**", [
        ("pickerApps", "Add input: running apps, system audio, hardware inputs and other Junctions."),
        ("inputOptions", "An Input's Options: Exclusive, Feeds Bus and Remove."),
        ("sourceOff", "An Input switched off is silent in the Junction; the app plays on.")]),
    ("manual", "**Links** are the lines between", [
        ("linkDrag", "Drag from one channel to another to link them."),
        ("linkKeys", "The same with the keyboard: Enter, arrows, Enter.")]),
    ("manual", "**Cables** have their own view", [
        ("newCable", "A new Cable: pick the app that plays and the app that listens."),
        ("cable", "A Cable from Firefox into OBS.")]),
    ("manual", "**Hear what you send.**", [("addListen", "Add listen output: your headphones, speakers, or the system default.")]),
    ("manual", "**Separate tracks.** Add Bus channels", [
        ("addBus", "Add Bus channels: a stereo pair or a mono channel."),
        ("multichannel", "Two stereo tracks on one Junction.")]),
    ("manual", "**More channels from an audio interface.**", [("proAudio", "The picker offers all channels of an interface in Pro Audio.")]),
    ("manual", "**Microphone for apps**: a checked app", [
        ("useDefault", "The Default device menu."),
        ("appMic", "Microphone for apps: the browser records from this Junction whatever it picked.")]),
    ("manual", "**Junction is off", [
        ("feedback", "Feeds back: the Input's Options explain what happens and what to do."),
        ("feedbackPicker", "The picker warns before you add an app that records from here."),
        ("btWarning", "A Bluetooth headset's mic lowers playback quality: the picker says so first."),
        ("offline", "A device that is not plugged in waits."),
        ("appClosed", "An app that is not playing waits too."),
        ("linkOverridden", "Another tool removed a link: Restore, or Leave as is.")]),
    ("manual", "- **From template…** (in New", [
        ("newMenu", "New: a Junction, a Cable, a template or a preset."),
        ("exportPreset", "Export preset: choose what goes into the file."),
        ("import", "Import existing setups made with null sinks or pw-loopback.")]),
    ("manual", "- **Appearance**: on Omarchy", [("flexoki", "On Omarchy JUNC takes the colours of the current theme.")]),
    ("manual", "Every action has a key.", [("commandPalette", "Ctrl+K: the command palette.")]),
    ("manual", "keeps using the last good", [("configError", "A mistake in the file: JUNC says where and keeps the last good version.")]),
    ("manual", "Run **Run checks** in Settings", [("doctorIssue", "Run checks: what is wrong and the command that fixes it.")]),
    ("manual", "- **\"Can't reach the audio service\"**", [("serviceDown", "When the daemon is not running, the window says how to start it.")]),
    ("recipes", "## A mic for calls", [("appMic", "A mic for calls, with the browser's microphone pinned to it.")]),
    ("recipes", "## A stream mix you also hear", [("default", "A mix of apps and a mic, heard on the headphones.")]),
    ("recipes", "## One app straight into another", [("cable", "A Cable from Firefox into OBS.")]),
    ("recipes", "## Separate tracks for recording", [("multichannel", "Each source on its own pair of Bus channels.")]),
    ("recipes", "## Move an existing setup into JUNC", [("import", "Settings → Existing setups → Import.")]),
    ("presets", "## Templates first", [("onboardTemplates", "The built-in templates.")]),
    ("presets", "## Export and import", [("exportPreset", "Export preset.")]),
    ("config", "## An app's microphone", [("appMic", "mic_for in the window: Microphone for apps.")]),
    ("config", "## Feedback: an app that hears itself", [("feedback", "The window shows the same warning.")]),
    ("config", "## Links", [("linkDrag", "Links in the window.")]),
    ("config", "## Cables", [("cable", "A Cable in the window.")]),
    ("troubleshooting", "## Common situations", [("doctorIssue", "junc doctor, as Run checks in the window.")]),
]

LINKS = {os.path.normpath(src): slug + ".html" for slug, _, src, _ in PAGES}


def slugify(text, seen):
    s = re.sub(r"<[^>]+>", "", text)
    s = html.unescape(s).strip().lower()
    s = re.sub(r"[^\w\- ]", "", s)
    s = s.replace(" ", "-")
    base, n = s, 1
    while s in seen:
        s = f"{base}-{n}"
        n += 1
    seen.add(s)
    return s


def rewrite_link(url, src):
    if re.match(r"^[a-z]+:", url) or url.startswith("#"):
        return url
    path, _, frag = url.partition("#")
    target = os.path.normpath(os.path.join(os.path.dirname(src), path))
    if target in LINKS:
        return LINKS[target] + ("#" + frag if frag else "")
    return f"{REPO}/blob/main/{target}" + ("#" + frag if frag else "")


def inline(text, src):
    keep = []

    def stash(s):
        keep.append(s)
        return f"\x00{len(keep) - 1}\x00"

    text = re.sub(r"`([^`]+)`", lambda m: stash(f"<code>{html.escape(m.group(1))}</code>"), text)
    text = re.sub(r"<(https?://[^>]+)>", lambda m: stash(f'<a href="{m.group(1)}">{html.escape(m.group(1))}</a>'), text)
    text = html.escape(text, quote=False)

    def link(m):
        href = rewrite_link(html.unescape(m.group(2)), src)
        return f'<a href="{html.escape(href)}">{m.group(1)}</a>'

    text = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", link, text)
    text = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", text)
    text = re.sub(r"(?<![\w*])\*(?!\s)(.+?)(?<!\s)\*(?![\w*])", r"<em>\1</em>", text)
    for _ in range(3):
        text = re.sub(r"\x00(\d+)\x00", lambda m: keep[int(m.group(1))], text)
    return text


LIST_RE = re.compile(r"^( *)([-*]|\d+\.) +(.*)$")
FENCE_RE = re.compile(r"^( *)(```+|~~~+)\s*([\w+-]*)\s*$")


def is_table(lines, i):
    return (i + 1 < len(lines) and lines[i].lstrip().startswith("|")
            and re.match(r"^\s*\|?\s*:?-{3,}", lines[i + 1]))


def cells(row):
    row = row.strip()
    if row.startswith("|"):
        row = row[1:]
    if row.endswith("|") and not row.endswith("\\|"):
        row = row[:-1]
    parts, cur, code = [], "", False
    for ch in row:
        if ch == "`":
            code = not code
        if ch == "|" and not code and not cur.endswith("\\"):
            parts.append(cur)
            cur = ""
        else:
            cur += ch
    parts.append(cur)
    return [p.strip().replace("\\|", "|") for p in parts]


class Doc:
    def __init__(self, src, slug):
        self.src = src
        self.slug = slug
        self.seen = set()
        self.toc = []
        self.title = ""
        self.figures = [f for f in FIGURES if f[0] == slug]
        self.used = set()

    def figure_after(self, raw):
        out = ""
        for i, (_, anchor, shots) in enumerate(self.figures):
            if i in self.used or anchor not in raw:
                continue
            self.used.add(i)
            items = "".join(
                f'<figure class="docshot"><button type="button" class="zoom" aria-label="Enlarge: {html.escape(cap)}">'
                f'<img loading="lazy" src="../img/docs/{name}.webp" width="1440" height="900" alt="{html.escape(cap)}"></button>'
                f"<figcaption>{html.escape(cap)}</figcaption></figure>"
                for name, cap in shots)
            out += f'<div class="shots shots--{min(len(shots), 2)}">{items}</div>\n'
        return out

    def blocks(self, lines, depth=0):
        out, i = [], 0
        while i < len(lines):
            line = lines[i]
            if not line.strip():
                i += 1
                continue
            m = FENCE_RE.match(line)
            if m:
                ind, fence, lang = m.groups()
                j, body = i + 1, []
                while j < len(lines) and not lines[j].strip().startswith(fence):
                    body.append(lines[j][len(ind):] if lines[j].startswith(ind) else lines[j])
                    j += 1
                cls = f' class="lang-{lang}"' if lang else ""
                label = {"sh": "sh", "toml": "toml", "json": "json", "xml": "xml", "": "txt"}.get(lang, lang)
                out.append(f'<div class="code"><span class="code__lang">{label}</span>'
                           f'<button type="button" class="code__copy">COPY</button>'
                           f"<pre{cls}><code>{html.escape(chr(10).join(body))}</code></pre></div>")
                raw = "\n".join(lines[i:j + 1])
                i = j + 1
                out.append(self.figure_after(raw))
                continue
            m = re.match(r"^(#{1,6}) +(.*?)\s*#*$", line)
            if m and depth == 0:
                level, text = len(m.group(1)), m.group(2)
                body = inline(text, self.src)
                if level == 1:
                    self.title = re.sub(r"<[^>]+>", "", body)
                    i += 1
                    continue
                hid = slugify(body, self.seen)
                if level == 2:
                    self.toc.append((hid, re.sub(r"<[^>]+>", "", body)))
                out.append(f'<h{level} id="{hid}"><a class="anchor" href="#{hid}" aria-hidden="true">#</a>{body}</h{level}>')
                out.append(self.figure_after(line))
                i += 1
                continue
            if is_table(lines, i):
                head = cells(lines[i])
                aligns = []
                for c in cells(lines[i + 1]):
                    aligns.append("right" if c.endswith(":") and not c.startswith(":")
                                  else "center" if c.startswith(":") and c.endswith(":") else "")
                j, rows = i + 2, []
                while j < len(lines) and lines[j].lstrip().startswith("|"):
                    rows.append(cells(lines[j]))
                    j += 1

                def td(tag, c, k):
                    a = aligns[k] if k < len(aligns) else ""
                    style = f' style="text-align:{a}"' if a else ""
                    return f"<{tag}{style}>{inline(c, self.src)}</{tag}>"

                t = "<thead><tr>" + "".join(td("th", c, k) for k, c in enumerate(head)) + "</tr></thead><tbody>"
                t += "".join("<tr>" + "".join(td("td", c, k) for k, c in enumerate(r)) + "</tr>" for r in rows)
                out.append(f'<div class="table"><table>{t}</tbody></table></div>')
                out.append(self.figure_after("\n".join(lines[i:j])))
                i = j
                continue
            m = LIST_RE.match(line)
            if m and len(m.group(1)) == 0:
                ordered = m.group(2)[0].isdigit()
                items, j, loose = [], i, False
                while j < len(lines):
                    m2 = LIST_RE.match(lines[j])
                    if not m2 or len(m2.group(1)) != 0 or m2.group(2)[0].isdigit() != ordered:
                        break
                    width = len(m2.group(0)) - len(m2.group(3))
                    body = [m2.group(3)]
                    j += 1
                    while j < len(lines):
                        nxt = lines[j]
                        if not nxt.strip():
                            if j + 1 < len(lines) and lines[j + 1].startswith(" " * 2) and lines[j + 1].strip():
                                body.append("")
                                loose = True
                                j += 1
                                continue
                            break
                        if nxt.startswith(" "):
                            body.append(nxt[min(width, len(nxt) - len(nxt.lstrip())):])
                            j += 1
                            continue
                        if LIST_RE.match(nxt) or FENCE_RE.match(nxt) or nxt.startswith("#") or is_table(lines, j):
                            break
                        body.append(nxt)
                        j += 1
                    items.append(body)
                    if j < len(lines) and not lines[j].strip() and j + 1 < len(lines):
                        m3 = LIST_RE.match(lines[j + 1])
                        if m3 and len(m3.group(1)) == 0 and m3.group(2)[0].isdigit() == ordered:
                            loose = True
                            j += 1
                tag = "ol" if ordered else "ul"
                # The manual's own contents list: the sidebar shows it already.
                if depth == 0 and all(re.fullmatch(r"\[[^\]]+\]\(#[^)]+\)", " ".join(b).strip()) for b in items):
                    i = j
                    continue
                lis = []
                for body in items:
                    inner = self.blocks(body, depth + 1)
                    if not loose and inner.count("<p>") == 1 and inner.startswith("<p>"):
                        inner = inner.replace("<p>", "", 1).replace("</p>", "", 1)
                    lis.append(f"<li>{inner}</li>")
                out.append(f"<{tag}>{''.join(lis)}</{tag}>")
                if depth == 0:
                    out.append(self.figure_after("\n".join(lines[i:j])))
                i = j
                continue
            j, para = i, []
            while j < len(lines) and lines[j].strip():
                if j > i and (LIST_RE.match(lines[j]) and not lines[j].startswith(" ")
                              or FENCE_RE.match(lines[j]) or lines[j].startswith("#") or is_table(lines, j)):
                    break
                para.append(lines[j].strip())
                j += 1
            raw = ""
            for k, part in enumerate(para):
                # A word broken over two lines ("Re-" / "check") joins up again.
                joins = k and raw.endswith("-") and part[:1].isalpha() and part[:1].islower()
                raw += ("" if joins or not k else " ") + part
            out.append(f"<p>{inline(raw, self.src)}</p>")
            if depth == 0:
                out.append(self.figure_after("\n".join(lines[i:j])))
            i = j
        return "\n".join(o for o in out if o)


def nav(current, toc):
    items = []
    for slug, title, _, _ in PAGES:
        cur = ' aria-current="page"' if slug == current else ""
        sub = ""
        if slug == current and toc:
            sub = "<ol>" + "".join(f'<li><a href="#{h}">{html.escape(t)}</a></li>' for h, t in toc) + "</ol>"
        items.append(f'<li><a href="{slug}.html"{cur}>{html.escape(title)}</a>{sub}</li>')
    return "<ol class=\"docnav__pages\">" + "".join(items) + "</ol>"


HEAD = """<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} · JUNC</title>
<meta name="description" content="{summary}">
<link rel="icon" href="../img/favicon.png">
<link rel="stylesheet" href="../docs.css">
</head>
<body class="docs">
<a class="skip" href="#doc">Skip to the text</a>
<header class="status" aria-label="Status line">
  <a class="status__brand" href="../"><img src="../img/junc.svg" width="20" height="20" alt=""> JUNC</a>
  <span class="status__path" aria-hidden="true">~/docs/{slug}</span>
  <nav class="status__nav" aria-label="Site">
    <a href="manual.html">Manual</a><a href="recipes.html">Recipes</a><a href="reference.html">CLI</a><a href="../#install">Install</a><a href="{repo}">GitHub</a>
  </nav>
  <button class="status__menu" type="button" aria-expanded="false" aria-controls="docnav">PAGES</button>
</header>
"""


def page(slug, title, src, summary):
    lines = open(os.path.join(ROOT, src), encoding="utf-8").read().split("\n")
    if lines and lines[0] == "---":
        end = lines.index("---", 1)
        lines = lines[end + 1:]
    # The generated reference opens with a note for the repository's editors.
    lines = [ln for ln in lines if not ln.startswith("Generated by `cargo xtask")
             and ln != "and its error table; do not edit by hand."]
    doc = Doc(src, slug)
    body = doc.blocks(lines)
    missing = [f[1] for k, f in enumerate(doc.figures) if k not in doc.used]
    if missing:
        sys.exit(f"build-docs: {src}: no block matches the figure anchor(s) {missing}")
    note = f'<p class="doc__note">{SKILL_NOTE}</p>' if src.startswith("skill/") else ""
    k = [p[0] for p in PAGES].index(slug)
    prev = PAGES[k - 1] if k > 0 else None
    nxt = PAGES[k + 1] if k + 1 < len(PAGES) else None
    pager = '<nav class="pager" aria-label="Pages">'
    pager += f'<a class="key" href="{prev[0]}.html"><span class="key__cap">← PREV</span><span class="key__sub">{html.escape(prev[1])}</span></a>' if prev else "<span></span>"
    pager += f'<a class="key key--go" href="{nxt[0]}.html"><span class="key__cap">NEXT →</span><span class="key__sub">{html.escape(nxt[1])}</span></a>' if nxt else "<span></span>"
    pager += "</nav>"
    return (HEAD.format(title=html.escape(doc.title or title), summary=html.escape(summary), slug=slug, repo=REPO)
            + f'<div class="docwrap">\n<aside class="docnav" id="docnav" aria-label="Documentation">{nav(slug, doc.toc)}</aside>\n'
            + f'<main class="doc" id="doc">\n<p class="doc__crumb"><a href="../">JUNC</a> / docs / {html.escape(title)}</p>\n'
            + f'<h1 class="doc__title">{html.escape(doc.title or title)}</h1>\n<p class="doc__lede">{html.escape(summary)}</p>\n{note}\n'
            + body
            + f'\n<p class="doc__src">Source: <a href="{REPO}/blob/main/{src}">{src}</a>, built for the site from the repository.</p>\n'
            + pager + "\n</main>\n</div>\n"
            + '<dialog class="lightbox" id="lightbox" aria-label="Screenshot"><button class="lightbox__close" type="button" aria-label="Close">ESC</button><figure><img alt=""><figcaption></figcaption></figure></dialog>\n'
            + '<script src="../docs.js" defer></script>\n</body>\n</html>\n')


def index():
    cards = "".join(
        f'<li><a class="doccard" href="{slug}.html"><b>{html.escape(title)}</b><span>{html.escape(summary)}</span></a></li>'
        for slug, title, _, summary in PAGES)
    return (HEAD.format(title="Documentation", summary="The JUNC manual, recipes and references.", slug="", repo=REPO)
            + f'<div class="docwrap">\n<aside class="docnav" id="docnav" aria-label="Documentation">{nav("", [])}</aside>\n'
            + '<main class="doc" id="doc">\n<p class="doc__crumb"><a href="../">JUNC</a> / docs</p>\n'
            + '<h1 class="doc__title">Documentation</h1>\n'
            + '<p class="doc__lede">Everything from the repository, with screenshots. The same text ships with the package: <code>man junc</code>, <code>man juncd</code>.</p>\n'
            + f'<ul class="doccards">{cards}</ul>\n</main>\n</div>\n<script src="../docs.js" defer></script>\n</body>\n</html>\n')


def main():
    os.makedirs(OUT, exist_ok=True)
    for slug, title, src, summary in PAGES:
        with open(os.path.join(OUT, slug + ".html"), "w", encoding="utf-8") as f:
            f.write(page(slug, title, src, summary))
    with open(os.path.join(OUT, "index.html"), "w", encoding="utf-8") as f:
        f.write(index())
    shots = {name for _, _, s in FIGURES for name, _ in s}
    for name in sorted(shots):
        if not os.path.exists(os.path.join(ROOT, "site", "img", "docs", name + ".webp")):
            sys.exit(f"build-docs: site/img/docs/{name}.webp is missing")
    print(f"build-docs: {len(PAGES) + 1} pages, {len(shots)} screenshots")


if __name__ == "__main__":
    main()
