# Handcraft design plan

Status: v1, written before any UI code of the 0.2 redesign.
Scope: the floating pill, its expanded card, the in-field "stitch" animation, sound, settings surface and the Windows technical approach for all of it.

> North star: a quiet companion that fixes your writing as you type. A presence, not a window.
> When in doubt: smaller, quieter, slower.

---

## 0. How this plan was made (and its limits)

Research was done with web search on 2026-12-18. Search results were uneven. Where a source gave a concrete number, it is cited. Where it did not, the number in this plan is **our own decision** and is marked `(own)`. Nothing here claims to be a measured Wispr or Raycast value unless a source says so. Pixel values for competitors are mostly unpublished; we borrowed *principles*, not pixels.

Sources consulted (short notes, URL, takeaway):

| Topic | URL | Takeaway used |
|---|---|---|
| Wispr Flow overlay | https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md ; https://github.com/orangeaka/pillfloat | Pill sits bottom-centre, dark, white level bars, near-instant finish, no partial text. Users want to move and hide it (a third-party tool exists only to move it). Renders in a larger transparent window (~440x300), so click-through margins matter. |
| Superwhisper mini window | https://superwhisper.com/docs/get-started/interface-rec-window ; https://superwhisper.userjot.com/board/p/minimal-small-recording-indicator-next-to-cursor | Mini mode = waveform only, controls on hover. Users ask for a smaller indicator next to the cursor and complain when an always-on-top widget blocks clicks. |
| Raycast | https://raw.githubusercontent.com/emilkowalski/skills/main/skills/review-animations/STANDARDS.md ; https://blakecrosley.com/guides/design/raycast | Native vibrancy; **no open/close animation** because it is used hundreds of times a day. Lesson: repeated actions must be near-instant. |
| Dynamic Island / springs | https://developer.apple.com/videos/play/wwdc2023/10158/ ; https://developer.apple.com/documentation/swiftui/spring.md | Springs are described by duration + bounce (damping ratio); a spring can start from the current velocity, which is what makes morphs interruptible. No official island values are published. |
| Grammarly / LanguageTool | https://www.grammarly.com/blog/engineering/making-grammarly-feel-native-on-every-website/ ; https://support.grammarly.com/hc/en-us/articles/5321259769357 | Underlines are less intrusive than a floating badge; the badge in the field corner is the most complained-about element (covers buttons, hard to dismiss). Underlines are drawn as an overlay, never by editing the host. |
| Linear | https://linear.app/changelog/2026-03-12-ui-refresh ; https://linear.app/now/linear-liquid-glass | "Don't compete for attention you haven't earned." Frosted glass kept legible: no refraction tricks, respects accessibility settings. |
| Granola | https://www.granola.ai/blog/a-new-look-for-granola | Calm and steady for fast users; deliberately imperfect hand-drawn logo. Warm, restrained palette. |
| Cursor | https://cursor.com/docs/tab/overview ; https://cursor.com/docs/inline-edit/overview | Tab accepts, Esc rejects or just keep typing. Users keep asking for per-chunk accept. Auto-applied edits with no review UI generated complaints, so we always keep undo. |
| Things 3 | https://culturedcode.com/things/features/ ; https://www.macstories.net/reviews/things-3-beauty-and-delight-in-a-task-manager/ | Delight comes from motion that preserves context ("unfolding animations keep your place") and objects that feel physical. |
| Arc | No usable page found in search. Treated from general knowledge only: soft-radius floating surfaces, dim neutral chrome, one colour accent. Not relied on. |
| UI sound | https://m2.material.io/design/sound/applying-sound-to-ui.html ; https://www.toptal.com/designers/ux/ux-sounds-guide | Soft UI sounds are short (mostly under 300 ms), quiet by default (about 0.3 of full scale), user-controllable, never on high-frequency actions like keystrokes. |
| Windows backdrop | https://learn.microsoft.com/windows/win32/api/dwmapi/ne-dwmapi-dwm_systembackdrop_type ; https://docs.rs/crate/window-vibrancy/latest/source/src/windows.rs ; https://wezterm.org/config/lua/config/win32_system_backdrop.html | `DWMWA_SYSTEMBACKDROP_TYPE` (attribute 38) needs Windows 11 build 22621+; `TRANSIENTWINDOW` is the acrylic-style value for popups. Window must not be fully opaque. |
| Acrylic drag lag | https://github.com/selastingeorge/Win32-Acrylic-Effect ; https://forum.obsidian.md/t/translucent-window-setting-results-in-increasingly-laggy-window-drag-movements-as-mouse-polling-frequency-increases/6829 | `SetWindowCompositionAttribute` acrylic lags while dragging on Windows 10 1903 and some later builds. Common mitigation: plain blur (or no blur) while dragging. |
| Overlay styles | https://devblogs.microsoft.com/oldnewthing/20240919-00/ ; https://learn.microsoft.com/windows/win32/winmsg/extended-window-styles | `WS_EX_NOACTIVATE` alone is not enough: also answer `WM_MOUSEACTIVATE` with `MA_NOACTIVATE`. Click-through = `WS_EX_LAYERED|WS_EX_TRANSPARENT`. |
| Caret via UIA | https://learn.microsoft.com/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextpattern2-getcaretrange ; https://learn.microsoft.com/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextrange-getboundingrectangles | `GetCaretRange` returns a zero-length range; `GetBoundingRectangles` returns nothing for a degenerate range, so expand to a character or line first, or fall back to the control rectangle. |
| Slint winit hooks | https://docs.rs/i-slint-backend-winit | `WinitWindowAccessor::with_winit_window` and window-attribute hooks give access to the native window for style changes. |

Gaps, said plainly: no hard numbers from Wispr, Raycast, Arc or Linear for sizes or timings; the Slint search returned nothing on `Path` dashes or tray internals, so those were checked against the Slint version in `Cargo.lock` and by building. Everything marked `(own)` was tuned by judgement and must be checked by eye in the self-review loop.

---

## 1. Reference study

| Product | Size / placement | Material | Motion & sound | Borrow | Avoid |
|---|---|---|---|---|---|
| Wispr Flow | Small dark pill, bottom-centre, in a larger transparent window | Dark, minimal, white bars | Near-instant finish, no partial text | One tiny always-there pill; result appears at once, never streams into the field | Hard-wired position; transparent window margin that eats clicks |
| Superwhisper | Mini window, waveform only, controls on hover | Compact, flat | Hover reveals controls | Hover-to-reveal; quiet by default | Blocking clicks underneath; no cursor-adjacent mode |
| Raycast | Centred palette | Native vibrancy | No open/close animation | Instant for anything repeated; native material | Decorative stagger on frequent actions |
| Dynamic Island | Pill that morphs by activity | Black, continuous radius | Springs with velocity carry-over | Container morphs first, content fades in after; interruptible | Bounce on every change; novelty |
| Grammarly | Corner badge + underlines | Light cards | Underline hover cards | Underline = lowest-friction marker | The floating corner badge (covers UI); cannot be dismissed easily |
| LanguageTool | Underlines + side panel | Plain | None | Inline, explainable edits | Visual noise |
| Linear | Dense app | Frosted glass, neutral | Short, calm | Neutral ink + one accent; "don't compete for attention you haven't earned" | Refraction effects that hurt legibility |
| Granola | Notepad | Warm, restrained | Calm | Warm neutrals; hand-made character (our stitch) | Gray-on-gray low contrast |
| Cursor | Inline diff + Tab | Editor-native | Tab/Esc, keep typing rejects | Keyboard-first accept; word-level diff | Silent auto-apply with no review path |
| Things 3 | Task app | Soft, physical | Context-preserving unfold | Physical metaphor, tiny delights | Over-long animations |
| Recent glass utilities (Linear mobile glass, open-source `window-vibrancy` users) | n/a | Frosted blur + tint | n/a | Blur + tint + edge light is the 2025-26 baseline | Blur without a tint fallback (unreadable on busy backgrounds) |

What makes them feel premium, in one sentence each:
1. They stay out of the way until needed (Wispr, Superwhisper, Raycast).
2. The container animates before the content (Dynamic Island).
3. The marker is part of the text, not a window on top of it (Grammarly underlines).
4. One accent, neutral everything else (Linear, Granola).
5. Repeated actions are near-instant; rare ones may be gracious (Raycast vs Things).

---

## 2. Design principles

1. **Presence, not window.** At rest Handcraft is a 36x4 thread. It never becomes a panel unless asked.
2. **Earn attention.** Visual weight is proportional to need. Success is a whisper, an error is a sentence, a setup request is a button.
3. **The stitch is the signature.** The dotted thread is logo, spinner and ornament. It is the only recurring graphic.
4. **One living accent.** Lavender to mint is used for the working shimmer, the edge highlight and the changed-word underline. No red for corrections.
5. **Container first, content second.** Size and radius move together; text fades in after the shape settles.
6. **Never in the way.** Never takes focus, never covers the caret, fades while you type fast, never captures clicks outside its own pixels.
7. **Honest.** The pill never claims "looks good" unless a real check ran on a real engine. Missing model, wrong language, protected field and network errors each have their own words.
8. **Reversible.** Every change can be undone: native Ctrl+Z, an undo hotkey and a 3 s chip.

---

## 3. Design tokens

All tokens live in `crates/app/ui/theme.slint` globals `Palette`, `Glass`, `Accent`, `Type`, `Space`, `Radius`, `Motion`. Components never use raw colours.

### 3.1 Colour

| Token | Dark (default) | Light | Use |
|---|---|---|---|
| `ink-1` | `#F3F1F8` | `#1B1A22` | Primary text |
| `ink-2` | `#B3B0C2` | `#4F4D5E` | Secondary text |
| `ink-3` | `#7C7990` | `#767487` | Hints, disabled (not for required info) |
| `glass-tint` | `#15131D` @ 0.62 | `#FBFAFF` @ 0.68 | Fill over the backdrop blur |
| `glass-tint-solid` | `#15131D` @ 0.94 | `#FBFAFF` @ 0.96 | Fallback when no backdrop blur is available, or high-contrast |
| `edge-hi` | `#FFFFFF` @ 0.34 | `#FFFFFF` @ 0.9 | Top-left edge light |
| `edge-lo` | `#FFFFFF` @ 0.05 | `#1B1A22` @ 0.08 | Bottom-right edge |
| `inner-glow` | accent-1 @ 0.10 | accent-1 @ 0.14 | Inset 12px glow, top |
| `shadow` | accent-1 @ 0.16, blur 32, y 8 | accent-1 @ 0.18, blur 28, y 6 | Large, soft, tinted |
| `grain` | 2% noise tile | 1.5% | Anti-banding |
| `warn` | `#E8C987` | `#8A6A1E` | Soft amber for "can't edit"/"offline" glyphs (never red) |

Contrast checks (own, computed on the solid fallback): `ink-1` on `glass-tint-solid` dark = 15.6:1; `ink-2` = 8.1:1; light `ink-1` = 15.1:1; `ink-2` = 7.4:1. `ink-3` is never used for text the user must read (it is 4.0:1 dark and is decoration/hint only). Text on the translucent tint is always checked against the *solid* fallback value, which is the worst case for dark and the best case for light, and glass is automatically swapped for solid under high contrast or reduced transparency.

### 3.2 Accent presets (setting: 3 presets)

| Preset | Stops |
|---|---|
| Lavender-Mint (default) | `#B9A7FF` -> `#8FF0D0` |
| Dusk | `#FFC7A8` -> `#B9A7FF` |
| Sage | `#8FF0D0` -> `#8CC8FF` |

Accent text on glass is only used at 13 px bold or larger or as a non-text mark. Small text is always `ink-1/2`.

### 3.3 Blur and material

- Backdrop blur: acrylic-class, system-provided (see section 9). Tint layer above it (`glass-tint`). Grain above the tint.
- Layers, bottom to top: system backdrop -> tint -> inner glow (top, 12 px) -> grain -> content -> edge (1 px gradient border drawn as an outer 135 degree gradient rectangle with the inner tinted rectangle inset by 1 px).
- Fallbacks in order: Windows 11 22621+ system backdrop; Windows 10/early 11 `ACCENT_ENABLE_BLURBEHIND` (never acrylic, to avoid the drag lag); plain `glass-tint-solid`.

### 3.4 Shape, space, type

| Token | Value |
|---|---|
| Radius | thread 2; pill = height/2 (13-14); chip 12; card 16; inner controls 8 |
| Spacing grid | 4 px: 4, 8, 12, 16 |
| Idle thread | 36 x 4 |
| Hover/working pill | height 28, width 96-168 depending on label |
| Chip | height 28 |
| Card | width 320 max, content padding 12, max height 360 |
| Window margin for shadow | 12 px around the visible shape (click-through rule in section 8) |
| Font | `Segoe UI Variable Text` (fallback `Segoe UI`), UI 12 px/500, body 13 px/400, caption 11 px/500. Slint has no OpenType feature switch, so tabular numerals are approximated with fixed-width containers for counters. |
| Icons | 1.5 px stroke, round caps, 14 px grid, drawn with Slint `Path`; no icon font |

---

## 4. States and wireframes

State machine (pill):

```
hidden --toggle--> idle
idle --hover--> hover --leave(400ms)--> idle
idle --pause after typing--> checking --> (fixed | looks-good | skipped | suggestion | needs-setup | cant-edit | error)
checking --engine cold--> waking --> checking
fixed --3s--> idle      fixed --Ctrl+Z / undo hotkey / click Undo--> idle
suggestion --Tab--> fixed   suggestion --Esc / type--> idle
any --click--> card (expanded)   card --Esc--> previous
any --hide hotkey--> hidden
```

Wireframes (visible shape only; the window has a 12 px transparent margin).

```
HIDDEN         (nothing drawn. Tray icon only.)

IDLE           ▬▬▬▬▬                36x4, breathing accent, 3.2 s sine, opacity .45-.80

HOVER          ╭──────────────────╮  96x28
               │ ● Auto · Local   │  dot = engine state; text ink-2 12px
               ╰──────────────────╯

CHECKING       ╭───────────╮       thread widens to 64x28 only after 700 ms of work
(working)      │ ┈┈┈┈┈┈┈┈  │       dotted stitch shimmer (accent), no text
               ╰───────────╯       (under 700 ms: thread alone shimmers, no morph)

WAKING         ╭────────────────╮
               │ ┈┈ Waking up   │  slow shimmer (1.6 s)
               ╰────────────────╯

DONE           ╭──────────────────────╮
               │ ✓ Fixed 3 words  Undo│  chip 28 high, holds 3.0 s, then collapses
               ╰──────────────────────╯   Undo = quiet text button, accent underline

LOOKS GOOD     ╭────────────╮
               │ ✓ Looks good│          holds 1.2 s
               ╰────────────╯

SKIPPED        ╭─────────────────────────╮
               │ Not English · left alone │   holds 1.6 s, ink-2
               ╰─────────────────────────╯

SUGGESTION     ╭─────────────────────────────────╮
(not trusted   │ “I’d like to meet tomorrow.”  ⇥ │  shows result inline, 1 line, elided;
 for auto)     ╰─────────────────────────────────╯  Tab accepts, Esc dismisses, click = card

EXPANDED CARD  ╭────────────────────────────────────╮ 320 wide
(diff-first)   │ Fix · Local                    ✕   │
               │ I would like ̲t̲o̲ ̲m̲e̲e̲t̲ you tomorrow.   │  changed words: soft accent underline,
               │ ─────────────────────────────────  │  hover shows original in a tooltip chip
               │ Tab accept   Esc dismiss           │
               │ [ Rewrite… ] [ Improve prompt ]    │  explicit actions only here
               │ ⌄ More suggestions                 │
               ╰────────────────────────────────────╯

NEEDS SETUP    ╭─────────────────────────────────────────╮
(nudge)        │ Pick a model or connect an API to start │  shown once per session when typing is
               │                         [ Set up ]      │  detected in a supported field
               ╰─────────────────────────────────────────╯
SETUP CARD     ╭────────────────────────────────────╮
               │ Choose how Handcraft thinks        │
               │ ◉ Local (offline)  Qwen… 0.5 GB    │  recommended by the hardware probe
               │      [ Download ]                  │
               │ ○ Connect an API   (sends text out)│
               │      [ Connect… ]                  │
               ╰────────────────────────────────────╯

CAN'T EDIT     ╭──────────────────────────────╮
               │ ⚠ Can't edit here · password  │   reason variants: password field, terminal,
               ╰──────────────────────────────╯   elevated app, read-only, app paused

OFFLINE/ERROR  ╭────────────────────────────────────╮
               │ ⚠ API unreachable · will retry soon │  reason: offline, timeout, rate limit, key rejected
               ╰────────────────────────────────────╯  (no retry storm: back-off 5s, 15s, 60s, then wait for typing)

API INDICATOR  small cloud glyph (☁, 10 px, ink-2) at the left of the pill whenever the active
               engine is an API and auto mode is on. Hover text: "API · text leaves this PC".
UNDO CHIP      same as DONE; its “Undo” remains for 3.0 s with a thin accent line that drains.
```

Copy (final strings, lower friction, no exclamation marks):

| State | Text |
|---|---|
| Checking | (none; shimmer only; "Checking…" appears in the hover tooltip and accessible name) |
| Fixed | `Fixed 3 words` / `Fixed 1 word` |
| Looks good | `Looks good` |
| Skipped | `Not English · left alone` |
| Waking up | `Waking up` |
| Needs a model | `Pick a model or connect an API to start` |
| Can't edit | `Can't edit here · <reason>` |
| Offline/API error | `<Provider> unreachable` / `API key rejected` / `Rate limited · pausing` |
| Suggestion | the corrected sentence, then `Tab` hint |

---

## 5. In-field animation: the stitch sequence

Runs in a separate click-through overlay window placed over the sentence being fixed (caret rectangle, or control rectangle fallback). Total 640 ms for fast results; slow results simply hold the shimmer.

Storyboard (t = 0 when the corrected text is ready; thread starts earlier while checking):

| t (ms) | Event | Duration | Easing |
|---|---|---|---|
| -∞ → 0 | **Thread waits**: a dotted line (dot 2 px, gap 6 px) sits under the sentence baseline, shimmers: a bright accent band travels left to right, 1.2 s loop | loop | linear |
| 0 | Result trusted → "pull": the dots at the left end tighten (gap 6→3 px) | 120 | ease-out `cubic-bezier(.2,.7,.2,1)` |
| 0–280 | **Thread pulls through** left to right; each dot lifts 2 px on a sine so the thread reads as passing through the fabric | 280 | ease-in-out `cubic-bezier(.45,0,.2,1)` |
| 120 | Text swap in the field (paste) happens as the thread passes the first changed word; the field itself is not animated (host apps own it) | instant | — |
| 280–460 | Thread stays; changed words get a 1.5 px accent underline, same band as the thread | 180 | ease-out |
| 460–640 | **Dissolve**: dots fade out left to right, 8 ms stagger per dot, opacity 1→0 | 180 | ease-in `cubic-bezier(.4,0,1,1)` |
| 640 | Overlay window hidden | — | — |

Rules:
- The overlay is a hint. If its position cannot be found, no overlay is drawn; the pill result chip is enough.
- At most one overlay at a time; a new fix cancels and dissolves the previous in 80 ms.
- **Reduced motion** (Windows "animation effects" off, or app setting): no travel. Dots appear at once as a solid 1.5 px accent underline for 600 ms, then fade out in 120 ms linear.
- The thread's dots are Slint `Rectangle`s generated with `for i in count` and shown by `progress` (0..1) because Slint `Path` has no dash pattern; dot lift is a sine of `i`. (Verified by building the component in section 10, task P5.)

---

## 6. Motion spec

Slint has cubic-bezier easing but no physical spring. Springs are approximated by cubic-beziers with slight overshoot. All Slint property animations restart from the **current value** when the target changes, so every transition is interruptible (no snapshot/reset).

| Transition | Curve | Duration | Notes |
|---|---|---|---|
| Idle thread ↔ hover pill (w, h, radius together) | `cubic-bezier(.3,1.25,.4,1)` (soft spring, ~6% overshoot) | 280 | content fades in 80 ms after shape reaches 90% |
| Pill → working | same | 240 | morph only after 700 ms of work |
| Pill → chip (done/undo) | `cubic-bezier(.3,1.15,.4,1)` | 260 | |
| Chip → idle | `cubic-bezier(.4,0,.2,1)` | 220 | content fades out first (80 ms) |
| Pill → card | `cubic-bezier(.2,.9,.25,1)` no overshoot | 240 | card is a separate window; fade+translate 6 px |
| Card → closed | `cubic-bezier(.4,0,1,1)` | 140 | |
| Content fade | linear | 120 | |
| Breathing | sine, opacity .45↔.80 | 3200 loop | **stops** while the screen is locked or the pill is hidden to keep idle CPU near zero |
| Fade while typing | ease-out | 200 | to opacity 0.25 when keystroke rate high; back to 1.0 after 900 ms of quiet |
| Step away from caret | `cubic-bezier(.2,.9,.25,1)` | 220 | pill offsets 24 px if it would cover the caret |

Interruption rules: a new state target overrides the running one; content never animates until the shape is within 10% of target; at most one timer per state; hover leave has a 400 ms grace; Esc and Tab are never delayed by animation.

Idle cost rule: no continuous animation runs when nothing is visible. The breathing line is the only perpetual animation and it is a single opacity property (cheap). If measured idle CPU is above 0.5% on the dev machine, breathing becomes static at opacity .6 (decision hook in the Decisions Log).

---

## 7. Sound design

Principle: sound is a texture, not a notification. Off by default? **On, but quiet**, one setting toggles it, one slider sets volume. Muted automatically when the foreground app is in a fullscreen/presentation state (Windows `SHQueryUserNotificationState`) or the user has Windows "Do not disturb" on.

| Sound | When | Length | Synthesis |
|---|---|---|---|
| `tick` | Stitch begins pulling | 28 ms | filtered noise burst, 2.4 kHz band, 3 ms attack, exponential decay |
| `fix` | Fix applied | 160 ms | two sine notes with 12 ms attack, 120 ms decay, interval = major third rising (A5→C#6 base); each note has a soft 2nd harmonic at −18 dB |
| `undo` | Undo | 40 ms | the `tick` samples reversed |
| `soft` | Suggestion ready (not applied) | 70 ms | single sine note, 8 ms attack |

Pitch behaviour: `fix` base frequency rises with the number of fixes in the sentence: 1 → 880 Hz, 2 → 932 Hz, 3 → 988 Hz, 4+ → 1047 Hz (a half-step per count, cap at 4).
Volume: default 0.25 of full scale (≈ −12 dBFS peak), slider 0-100% maps to 0-0.5. Samples generated at start-up into 16-bit mono WAV buffers at 44.1 kHz (about 14 KB total), no audio files shipped.
Rate limit: at most one sound per 250 ms, and at most 6 per minute from auto mode; `undo` is exempt from the per-minute cap.
Playback: Windows `PlaySoundW` from memory with `SND_MEMORY | SND_ASYNC | SND_NODEFAULT` (system library `winmm`, no new crate, no licence change). Buffers are kept alive for the playback window. macOS/Linux: no-op for now (documented as a graceful degrade); a later `rodio` option is rejected for now because it would add `cpal` and about 10 crates to a project that tracks every dependency in `THIRD-PARTY-LICENSES.txt`.

---

## 8. Interaction spec

### 8.1 Placement, dragging, snapping
- Default: bottom-centre of the primary monitor work area, 24 px above the taskbar.
- Drag by pressing anywhere on the pill (thread: a 16 px high invisible grab area) and moving more than 4 px. Position follows the pointer 1:1 (no easing on drag).
- Edge snapping: within 16 px of a work-area edge or its centre line, snap with a 120 ms ease-out. Hold Alt to disable snapping.
- Per-monitor memory: the position is stored per monitor (key = monitor device name + size) as an offset relative to its work area in 1/1000 units, so it survives resolution and DPI changes.
- The pill appears on the monitor of the foreground window.
- Step away: if the caret rectangle intersects the pill, the pill moves 24 px away from the caret along the shorter axis until the caret moves.

### 8.2 Hide and restore
- Hotkey `Ctrl+Alt+H`: toggle hidden. Tray menu: "Hide pill" / "Show pill". Setting "Hide pill completely" removes the window entirely (auto mode still works; results appear as the stitch overlay only plus a tray tooltip).
- Auto-hide when the foreground window is fullscreen (`SHQueryUserNotificationState` = busy/presentation/D3D fullscreen), restored when it ends.

### 8.3 Hotkeys
| Hotkey | Action | Setting |
|---|---|---|
| `Ctrl+Alt+Space` (existing) | Open the expanded card on the current field | rebindable |
| `Ctrl+Alt+Z` | Undo last auto fix (also works after chip is gone, for the last fix in the same field) | rebindable |
| `Ctrl+Alt+H` | Hide/show the pill | rebindable |
| `Tab` / `Esc` | Accept / dismiss while a suggestion is visible or the card is open | fixed |
Global hotkeys can be disabled one by one; failure to register is shown as a quiet state, never a modal.

### 8.4 Per-app rules
- Never run (hard-coded): password fields, terminal windows, elevated processes, Handcraft's own windows.
- Pause list: user-managed list of process names (e.g. `code.exe`). Tray menu: "Pause for <current app>". Stored in settings.
- API engine: auto mode with an API additionally requires the app to be on the **allow** list or "all apps" explicitly chosen in the opt-in notice (see section 9.7).

### 8.5 Keyboard and accessibility
- Fully usable without a pointer: card has a focus order (Accept, Rewrite, Improve prompt, More, Close), visible 2 px focus ring in accent, `Tab`/`Shift+Tab` inside the card, `Esc` closes.
- Screen reader: pill is a live region. Each state sets an `accessible-label` ("Handcraft: fixed 3 words. Undo available."). The in-field overlay is not exposed to accessibility.
- Contrast: see 3.1. High contrast / reduced transparency (Windows `HighContrast` flag or `UISettings` transparency off) switches to `glass-tint-solid` and a 1 px solid border.
- Reduced motion: honours Windows animation setting (`SPI_GETCLIENTAREAANIMATION`) and an app override. Shapes snap, fades remain (80 ms).
- Hit targets: any clickable element ≥ 24 x 24 px including padding.
- No sound-only information: every sound has a visual equal.

---

## 9. Technical approach (Slint + `crates/os`)

Rule: `handcraft-core` stays UI-free and OS-free. Anything touching HWND, UIA, registry or audio lives in `crates/os` behind traits in core, with no-op or degraded implementations on macOS/Linux so those targets still compile.

| # | Feature | Approach | Risk | Fallback |
|---|---|---|---|---|
| 9.1 | Transparent, frameless, always-on-top windows | Slint `no-frame: true; always-on-top: true; background: transparent;` plus renderer femtovg (already default). Verified by existing popup. | Low | none needed |
| 9.2 | Rounded corners | Draw rounded shape in Slint on the transparent window; do **not** rely on DWM corners for the pill | Low | — |
| 9.3 | Backdrop blur | `os::window::apply_backdrop(hwnd, Backdrop::Acrylic)`: Windows 11 22621+ `DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE=38, DWMSBT_TRANSIENTWINDOW=3)` after `DwmExtendFrameIntoClientArea(-1)`; since the drawn shape is smaller than the window, the system backdrop would fill the whole rectangle. **Decision**: use `DWMWA_WINDOW_CORNER_PREFERENCE=DWMWCP_ROUND` and size the *window* to the shape (no transparent margin) for Windows 11, and draw the shadow as the system shadow (`DWMNCRP`), not in Slint. On Windows 10 and older Windows 11: `SetWindowCompositionAttribute(ACCENT_ENABLE_BLURBEHIND)` (not acrylic: avoids drag lag) with the same window-sized-to-shape rule. | Medium: blur applies to the window rect, interacts with the transparent margin | If the window attribute call fails or build < 17763: tint-solid fill with Slint-drawn edge and shadow in a margin window. **Quality gate:** if on the test machine the blur looks wrong, ship tint-solid by default and keep blur behind a "Glass" setting (decision logged). |
| 9.4 | No-activate, tool window, always-on-top, not stealing clicks | `os::window::configure_overlay(hwnd, Kind)` sets `WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW` (no taskbar entry) via `SetWindowLongPtrW`, and subclasses `WM_MOUSEACTIVATE → MA_NOACTIVATE` (the old-new-thing finding) and `WM_NCHITTEST` for click-through margins. `SetWindowPos(HWND_TOPMOST, SWP_NOACTIVATE)` when showing. | Medium (Slint owns the wndproc; subclass via `SetWindowSubclass` from comctl32) | Without subclass: keep `WS_EX_NOACTIVATE` and avoid `show()` activation by using `ShowWindow(SW_SHOWNOACTIVATE)` |
| 9.5 | Click-through stitch overlay | Separate small Slint window, `WS_EX_LAYERED|WS_EX_TRANSPARENT|WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW`, no backdrop, transparent background, sized to the sentence rectangle + 8 px. | Low-Medium | If creation fails: skip overlay |
| 9.6 | Caret/sentence rectangle | UIA `TextPattern`: caret = selection range (empty), expanded by one character (`MoveEndpointByUnit`) before `GetBoundingRectangles`; fall back to `GUITHREADINFO.rcCaret` (already in `focus.rs`) then to the control rectangle (already implemented). Rectangle is converted to the overlay's monitor DPI. | Medium (Chromium, Electron return nothing unless accessibility is on) | Control rectangle → no overlay |
| 9.7 | Silent capture of the current sentence | New `TextBridge::capture_sentence()` using UIA only (no clipboard, no key events): document text + caret offset, then `core::autofix::current_sentence`. Replacement selects exactly that UIA range, verifies the selected text equals the captured sentence, then pastes via the existing clipboard path (so **native Ctrl+Z undoes it**) and restores the clipboard. If the control has no `TextPattern`/`Select`, auto mode degrades to "suggestion only". | High | Suggestion in the pill, user presses Tab or opens the card |
| 9.8 | Typing pause detection | `GetLastInputInfo` polled every 250 ms **only while auto mode is on and the pill is visible or hidden-with-auto**. No keyboard hook, no key contents are ever read. Pause 750 ms (range 600-900); sentence end (`.`, `!`, `?` seen in the read text) shortens it to 450 ms. Mouse-only movement triggers at most one cheap UIA read per 1.5 s and is deduplicated by text hash. | Low | Poll interval relaxes to 500 ms when on battery |
| 9.9 | Multi-monitor / DPI | Per-monitor DPI aware (manifest already per-monitor). Positions stored in work-area fractions. Overlay uses physical pixels from UIA and Slint's `scale_factor` of the window. | Medium | Clamp to work area |
| 9.10 | Sound | `os::sound::SoundPlayer` trait impl for Windows via `PlaySoundW`, buffers generated by core `audio::synth` (pure function, unit-tested) | Low | no-op |
| 9.11 | Fullscreen/DND awareness | `SHQueryUserNotificationState` | Low | assume not fullscreen |
| 9.12 | Animations | Slint `animate` + `cubic-bezier`; breathing via `animation-iteration-count: -1`; a single `Timer` for state timeouts | Low | — |
| 9.13 | Process name for allow/block lists | `GetWindowThreadProcessId` + `QueryFullProcessImageNameW` | Low | treat as unknown (block in API mode) |

Slint specifics verified or to verify in the build: `with_winit_window` access via the `unstable-winit-030` feature already enabled in `crates/app/Cargo.toml`; HWND via the window's raw handle.

Engine rules (core):
- `EngineChoice { Local, Api }` stored in settings; the active engine can be switched in one tap. Connecting an API unloads the local worker (kept).
- API key stored **only** in the OS vault (`handcraft.api.key.<provider>`); non-secret config (provider, model, base URL, engine choice) in the settings table; the key never appears in argv, env, logs or settings.
- `AutoMode` only runs when an engine is actually usable. No usable engine → state `needs-setup`, never `looks-good`.

---

## 10. Implementation task list (ordered, with acceptance criteria)

| ID | Task | Acceptance |
|---|---|---|
| P0 | Keys and privacy fixes (curl via stdin config, vault storage, honest README/privacy wording) | `argv` of curl contains no key (unit test on the built config); key readable only from vault; README wording matches code |
| P1 | Engine state in core (`EngineChoice`, `EngineReadiness`) + honest popup states (replace "No spelling mistakes found" when no engine) | With no model and no API the popup shows "needs a model" and never "looks good"; unit tests for each state |
| P2 | `core::autofix`: sentence extraction, trust validation, rate limiter, latest-wins, language gate, per-app rules | Table-driven tests: sentence boundaries, Hinglish skipped, protected spans kept, oversized edits become suggestions |
| P3 | Bridge: `capture_sentence`, `replace_range`, process-name lookup, input-idle poller (Windows UIA + stubs elsewhere) | Manual test with a WinForms TextBox: typing a typo'd sentence fixes it in place; Ctrl+Z restores; password field untouched |
| P4 | Auto controller in the app (pause detection, warm-up, idle unload, rate limit, API opt-in notice, per-app lists) | Idle CPU ≈ 0; typing continuously never triggers requests; stale results discarded |
| P5 | Theme tokens + `Pill` + `Chip` + `StitchOverlay` + `SetupCard` components, state-to-view mapping in Rust | Every state in section 4 can be forced from a debug flag and screenshotted; matches tokens |
| P6 | OS window styling (no-activate, topmost, backdrop, click-through) | Pill never takes focus (foreground window handle unchanged after show/click); clicks outside the pill pass through; Windows 11 shows blur, others fall back |
| P7 | Drag, snap, per-monitor memory, hide/restore hotkey and tray, fade while typing, step away | Position survives restart; two-monitor and 150% DPI math covered by unit tests |
| P8 | Sound synth + player | Waveform unit tests (length, no clipping, pitch steps); rate-limit tests |
| P9 | Expanded card (diff-first) + settings page entries | Tab/Esc work; changed words underlined; settings listed in 11 |
| P10 | Self-review loop: screenshots of each state, contrast, reduced motion, idle CPU | Evidence recorded in section 12 |

Settings surface (kept tiny): Auto mode on/off; Engine Local/API; "Use auto mode with API" opt-in; per-app allow/block; sound on/off + volume; hotkeys; start with OS; hide pill completely; accent preset (3); glass on/off.

---

## 11. Decisions Log

| # | Decision | Why |
|---|---|---|
| D1 | Rest state is a 36x4 thread, pill only on hover/work | Wispr/Superwhisper users complain about always-visible widgets; Grammarly's badge is its most disliked element |
| D2 | Stitch dots are `Rectangle`s driven by a progress value, not a dashed `Path` | Slint paths have no dash pattern |
| D3 | Springs approximated with cubic-bezier overshoot | Slint has no spring primitive; property animations already restart from the current value, so interruption is free |
| D4 | `GetLastInputInfo` polling instead of a keyboard hook | A hook sees every key; polling sees only "time since last input", which fits the privacy promise |
| D5 | Replacement through select + paste + clipboard restore | Native Ctrl+Z undoes a paste; `SetValue` does not |
| D6 | Plain blur-behind on Windows 10, never acrylic | Documented drag lag on acrylic |
| D7 | Sound via `PlaySoundW` from synthesized buffers | No new crate, no licence entry, ~14 KB |
| D8 | No red anywhere; soft amber `warn` for can't-edit/offline | Changes should feel like care, not errors |
| D9 | Auto mode with an API is opt-in with a one-time notice and per-app allow list | Text leaves the PC; privacy promise must stay honest |
| D10 | API key lives only in the OS vault | Settings table and argv are visible to other software |
| D11 | Hinglish and any non-English text is skipped | Existing language gate; fixing is unsafe without a reliable model |
| D12 | Version 0.2.0 for this release (minor) | New feature set + redesign; 0.1.0 never had a published release |
| D13 | Glass is simulated (tint, soft edge highlight, no live backdrop blur) | A DWM backdrop is a rectangle with fixed corner radii and cannot follow a morphing pill; Windows 10 acrylic lags on drag. The tint is opaque enough to read on any page. The `glass` preference is reserved |
| D14 | The resting thread sits on a faint glass capsule (36x10, thread 3 px dots) | Screenshots showed pale dots vanishing on white pages; the capsule also gives a hover target |
| D15 | No continuous breathing animation at rest | A permanent animation keeps the renderer awake; idle CPU must stay near zero. Rest is static; motion only happens on state changes |
| D16 | `Tab` accepts a suggestion only while one is showing (registered then released) | A permanent global Tab hook would break Tab everywhere. Global `Esc` is not captured: typing again dismisses a suggestion |
| D17 | The in-field stitch only draws when the app reports a real caret rectangle | UI Automation does not give a trustworthy rectangle in every app; a thread in the wrong place is worse than none, so the pill alone carries the feedback |
| D18 | Per-app pause is a hotkey (`Ctrl+Alt+P`) plus lists in Settings | The foreground app is only known while the person is still in it; a tray click would already have moved focus |
| D19 | Pill size is set by the app per state, and a shrink waits 300 ms | The window must be big enough for the morph; sizing it once per state avoids a large transparent window that would eat clicks |
| D20 | Linux and macOS release jobs are optional and cannot block the Windows release | Windows is the only supported platform for this release |
| D21 | Release workflow publishes as a draft, uploads every asset, then un-drafts | A release is never visible half-uploaded |

---

## 12. Self-review against the references (done once before building)

- **Distinctive?** The stitch thread as logo/spinner/overlay is ours; no reference uses it. Breathing line as the resting state is closer to a presence indicator than any listed product. Kept.
- **Calm?** Too many text states risked noise. Removed an always-visible engine label (moved to hover), removed a "Checking…" text (shimmer only, text only in tooltip), shortened all strings to ≤ 5 words except the setup nudge.
- **Consistent?** One accent, one radius rule (pill = half height, card 16), one easing family. Chips and card share the same glass layers.
- **Risky?** Blur correctness and in-field rectangle placement are the two risks; both have a "tint-solid, no overlay" fallback that still reads as designed. Silent replacement has a "suggestion only" fallback. No design depends on a risky item to be usable.
- **Noise audit**: the "Undo" hotkey, sound and overlay are each independently switchable. If a state looks busy in screenshots it is removed rather than tuned (checked in P10).

### Self-review log (filled during P10)

Method: the app was run for real (debug build, scratch data dir), the pill states were cycled and captured at 1x scale on a 1920x1080 screen, and the crops were compared with the wireframes in section 4 and the tokens in section 3.

Findings and fixes:

1. **Resting thread vanished on white pages** - added a faint glass capsule behind it (D14).
2. **Pill clipped by the screen edge when it grew** - placement now keeps a home position and pulls the window inside the work area only while it is large, so it returns when it shrinks.
3. **Text elided in the suggestion and error states** - a hidden stitch still took layout width; the stitch is now only built in the working and done states, and the width estimate was widened.
4. **Setup nudge** reads as one calm line with a single chip; no change needed. The longest string (the setup nudge) is the only one above five words, as planned.
5. **No red anywhere**: the error state uses the soft amber `warn` colour on the same glass.
6. **Idle CPU**: about 0.5 percent of one core in an unoptimised debug build (poller wakes every 250 ms, fullscreen check every 2 s); the release build is lower. No animation runs at rest.

Not verified in this environment: typing into other apps to watch a full fix (the desktop was in use, so no keystrokes were sent into other people's windows), Windows 10, multi-monitor and high-DPI layouts. These remain in the final report as risks.
