# Research: Reusable UI Solutions for Zapret GUI

**Date:** 2026-12-27
**Sources researched (all read at source, not guessed):**

| Repo | Pinned rev / branch | What it is |
|---|---|---|
| [anomalyco/rune](https://github.com/anomalyco/rune) | `fe9b5cfd5409a32d66958d3ecad4645197ae2c75` | Rune UI framework (Rust, GPU-rendered). Crates: `rune`, `rune-kit` (facade), `rune-kit-core`, `rune-headless`, `rune-el`, `rune-host`, `rune-shell`, `rune-theme-opencode`, `rune-update` |
| [anomalyco/anomaly-rune-ui](https://github.com/anomalyco/anomaly-rune-ui) | `c173ff532bf40f114d5deabdd90ddb261b7c2934` | Anomaly's shared UI layer: theme, toasts, modals, palette, keycaps, settings shell, about pane. Includes a full reference app: `apps/showcase` |
| [anomalyco/opencode](https://github.com/anomalyco/opencode/tree/dev/packages/desktop) | `dev` (local checkout `39d1e459`, 2026-12-27 — same day as tip `9161ad38`) | OpenCode Desktop: production app built on Rune. **Pattern reference only** — its `opencode-ui` crate does not compile in ZYD |

**ZYD's current dependency set (compiles fine):** `rune` (default-features=false, `uber-shaders`), `rune-headless`, `rune-kit` (default-features=false, `extra-widgets`), `rune-theme-opencode`, `rune-update`, `anomaly-rune-ui`.

**Hard constraint:** `opencode-ui` (packages/desktop/crates/opencode-ui) and the opencode desktop app crates are **NOT** usable — they failed to compile in this project (net-trust, rustls ring feature conflicts). Everything below from opencode is a *pattern* to reimplement on Rune/anomaly-rune-ui primitives, never a crate to depend on.

**Key fact about ZYD's feature set:** `uber-shaders` implies `full-runtime` (rune/Cargo.toml: `uber-shaders = ["full-runtime", ...]`; `full-runtime` includes `dep:rune-shell`), so **Keymap, Chord, Keybind, Shortcut, and global-shortcut APIs are already compiled in**. `rune-kit` with only `extra-widgets` excludes `menu`, `shell-layout`, `table`, `ansi-log` — but those are *empty* feature flags in rune-kit-core (`menu = []`, `shell-layout = []`, `table = []`, `ansi-log = []`), so enabling them adds **no new dependencies**, just a Cargo.toml line.

---

## Quick-reference: top solutions ranked by feasibility

| # | Solution | Crate | Where | Effort |
|---|---|---|---|---|
| 1 | Sonner-style toasts (`ToastHost`/`ToastOverlay`) | anomaly-rune-ui | §1.1 | Low — dep already present |
| 2 | Modal system (`ModalPanel`/`ModalSheet`/`field_error`) | anomaly-rune-ui | §2.1 | Low |
| 3 | `ConfirmButton` (arm-then-confirm, replaces hand-rolled remove flow) | anomaly-rune-ui | §2.4 | Low |
| 4 | Window shortcuts via `AppSpec::on_key` + `El::on_key` | rune | §3.1 | Low — zero new deps |
| 5 | Theme switching: `dark: Option<bool>` state + `Paint::from_cx` + `Tx::set_color_scheme` | rune + anomaly-rune-ui | §4 | Low |
| 6 | `SettingsShell` + `NavItem` + `SidebarState` (replaces hand-rolled sidebar) | anomaly-rune-ui | §6.1 | Medium |
| 7 | `AboutPane` + `UpdateStatus` (About section + update card) | anomaly-rune-ui | §7.2 | Low |
| 8 | Updater progress pattern (persistent coalescing toast + result toast) | pattern from opencode, built on §1.1 | §7.1 | Medium |
| 9 | `CommandPalette` (⌘K quick jump) | anomaly-rune-ui | §8.2 | Low-Medium |
| 10 | `Callout` / `pulsing_dot` / `StatusPill` (replace emoji error rows & status bar) | anomaly-rune-ui | §5 | Low |
| 11 | `Keymap` + `on_action_id` (focus-scoped declarative shortcuts) | rune | §3.2 | Medium |
| 12 | `ShortcutRecorder` + `keycaps` (user-editable shortcuts UI) | anomaly-rune-ui + rune-headless | §3.4 | Medium |
| 13 | `SettingsSearch` (inline filter + jump-to-row) | anomaly-rune-ui | §6.4 | Medium |
| 14 | Global system shortcuts (`App::global_shortcut`, RegisterHotKey on Windows) | rune (rune-host/rune-shell) | §3.5 | Low — great for tray app |
| 15 | `AnsiLog` for the Logs section (needs `ansi-log` flag) | rune-kit | §8.6 | Low-Medium |

---

## 1. Toast notifications

### 1.1 `Toast` / `ToastHost` / `ToastOverlay` — Sonner-style stacked toasts ⭐ RECOMMENDED

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/toast.rs`
  (https://github.com/anomalyco/anomaly-rune-ui/blob/c173ff532bf40f114d5deabdd90ddb261b7c2934/crates/anomaly-rune-ui/src/toast.rs)
- **Crate:** `anomaly-rune-ui` (ZYD already depends on it)
- **What it is:** Sonner-style stacked toasts built directly on `rune_kit::ToastStack`: collapsed deck with up to 3 peeking cards, hover-spread expansion, timer pause on hover/pointer-hold/window-hidden, repeat-pulse micro-interaction, optional action buttons (e.g. Undo). Zero wall-clock calls — everything runs on `Tx::clock()` / `Tx::wake_at()`. Each card is a `SurfaceLevel::Overlay` surface that rises from the bottom edge.
- **API (verified from source):**

```rust
use anomaly_rune_ui::{Toast, ToastHost, ToastOverlay, Tone};
use rune::Tx;

// ── state ──────────────────────────────────────────────
pub struct AppState {
    pub toasts: ToastHost,          // ToastHost::new() / Default
    // ...
}

// ── pushing toasts (any handler with &mut Tx) ──────────
s.toasts.push(Toast::success("Service installed"), tx);
s.toasts.push(Toast::new("Export failed").description("Disk full").danger(), tx);
// single inline action button (e.g. Undo / Retry):
s.toasts.push(Toast::danger("Update check failed").action("retry", "Retry"), tx);
// persistent (no auto-dismiss) + coalescing key (see updater §7.1):
s.toasts.push(Toast::new("Checking for updates…").key("update-check").persistent(), tx);
// builders: Toast::new/success/warning/danger, .key(), .description(), .tone(),
//           .action(id, label), .duration(secs), .persistent(), .closable(bool)
// DEFAULT_DURATION = 4.0 s; tone drives glyph+color (Success=CIRCLE_CHECK, Danger=CIRCLE_X, …)

// ── AppSpec hooks ──────────────────────────────────────
AppSpec {
    // expire toasts + run pulses; returns true when the visible stack changed
    poll: Some(|s: &mut AppState, now: f64, tx: &mut Tx| s.toasts.tick(now, tx)),
    ..
}
// window hidden (tray minimize) → pause all timers; visible again → resume:
s.toasts.set_visible(false, tx);   // ToastPage::Hidden
s.toasts.set_visible(true, tx);    // ToastPage::Shown

// ── view: mount the overlay ────────────────────────────
let mut layer: Vec<El> = Vec::new();
// ...build window El...
ToastOverlay::new(&s.toasts, |s: &mut AppState| &mut s.toasts)
    .on_action(|s: &mut AppState, _toast_id, action_id, tx| {
        // toast auto-dismisses after the action runs
        match action_id { "retry" => s.check_update(tx), _ => {} }
    })
    .inset(20.0, 20.0)             // right/bottom corner insets (default 20/20)
    .mount(p, cx, &mut layer);     // bottom-right, 356 pt wide cards
rune_kit::root(window, layer)      // overlays draw above the window
```

- **Key behaviors:** same-`key` toast re-pushed while in front **updates in place and pulses** (coalescing); a11y: `role="region"` + `LiveRegion::Polite` (Assertive for Danger), announcements via `tx.announce()`; Reduce-Motion aware (fade in place instead of rising).
- **Limitation:** one action button per toast (`action: Option<ToastAction>`). For two-button results (Restart Now + Later) use a `ModalSheet` (§2.1) or a single-action toast + dismissal semantics. OpenCode's `Entry` supports `buttons: Vec<ToastButton>` — that part has no anomaly-rune-ui equivalent.
- **Porting feasibility: LOW effort.** The dep is already in Cargo.toml. Requires: (a) `toasts: ToastHost` field in `AppState`, (b) `poll` hook in `AppSpec`, (c) view returns `rune_kit::root(window, layer)` instead of a bare `col()` (ZYD's `main.rs::view` currently returns the layout tree directly — one-line restructure), (d) call `set_visible` from tray show/hide.
- **Reference wiring:** `apps/showcase/src/chrome.rs:51-53` (mount), `apps/showcase/src/state.rs:418-458` (push/tick/action handling), `apps/showcase/src/main.rs:75-77` (poll hook).

### 1.2 `Toast` / `ToastRegion` / `ToastStack` — lower-level rune-kit widgets

- **Repo/path:** rune → `crates/rune-kit-core/src/overlays/toast/mod.rs` + `overlays/toast/stack.rs` (re-exported as `rune_kit::toast_stack`)
  (https://github.com/anomalyco/rune/blob/fe9b5cfd5409a32d66958d3ecad4645197ae2c75/crates/rune-kit-core/src/overlays/toast/mod.rs)
- **Crate:** `rune-kit` (= `rune-kit-core` facade; always compiled, no feature gate)
- **API (verified):**

```rust
use rune_kit::{Toast, ToastRegion, glyphs, Kit};

let toast = Toast::new("saved", "Gespeichert")      // key, title
    .description("3 files written")
    .icon(k, &glyphs::CIRCLE_CHECK)                 // lead glyph from kit catalog
    .progress(0.67)                                 // static 3 pt bar, or .countdown(timer, secs, now)
    .closable()
    .on_close(|s: &mut App| s.toasts -= 1)
    .action(/* Button El */)
    .build(k);                                      // -> El

ToastRegion::new()
    .toast(toast)
    .pin(None, None, Some(32.0), Some(48.0))        // right/bottom inset (defaults 32/48)
    .gap(8.0)
    .build(k);
```

Also: `Toast::custom(key, body_el)`, `.role("alert")`, `.live_region(LiveRegion::Assertive)`, `.width()`, `.on_hover_change()`. Headless state machine: `ToastStack<T>` + `ToastEvent::{Shown, Dismissed, Tick, Page, PointerOver, PointerLeft, Pressed, Released}` + effects `ToastEffect::{Closed, WakeAt, Pulse}` (this is what `anomaly_rune_ui::ToastHost` wraps — §1.1 is the batteries-included version).
- **Porting feasibility: LOW.** Same dep status as §1.1. Use this directly only if you want a plainer non-stacked toast; prefer §1.1 for the polished Sonner look.

### 1.3 OpenCode Desktop's toast system (PATTERN ONLY — do not depend on it)

- **Repo/path:** opencode → `packages/desktop/crates/opencode-ui/src/toast/` (`state.rs`, `view.rs`) and host adapter `packages/desktop/apps/desktop/src/shell/chrome/status_toast.rs`
  (https://github.com/anomalyco/opencode/blob/dev/packages/desktop/crates/opencode-ui/src/toast/mod.rs)
- **Crate:** `opencode-ui` — **BLOCKED for ZYD** (the crate that failed to compile: net-trust/rustls ring tree).
- **What it does (for pattern mining):** `StatusToast<C>` state + free functions `show`, `update_id` (retitle/progress in place), `raise_id` (pulse to front), `say`/`succeed`/`fail`/`fail_details`/`waiting`, `dismiss`/`dismiss_id`, `poll`, `visibility`, `hotkey`/`key` (keyboard dismissal), `write_title` (titlebar pill). `DURATION = 5.0`. Also stacks via the same `rune_kit::ToastStack`.
- **Takeaways for ZYD:** the `update_id`-in-place + `raise_id`-pulse + titlebar-pill-when-closed triad is exactly what an updater needs (§7.1). `anomaly_rune_ui::ToastHost` covers ~80% of it (coalescing push, pulse, persistent, action); the missing pieces (multi-button entries, titlebar pill) are cheap to add on top of ZYD's existing custom titlebar (`src/ui/views.rs::build_titlebar`).
- **Porting feasibility: N/A as code; the pattern ports cleanly onto §1.1.**

---

## 2. Dialogs / modals

### 2.1 `ModalPanel` / `ModalSheet` / `ScrimBounds` / `field_error` ⭐ RECOMMENDED

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/modal.rs`
  (https://github.com/anomalyco/anomaly-rune-ui/blob/c173ff532bf40f114d5deabdd90ddb261b7c2934/crates/anomaly-rune-ui/src/modal.rs)
- **Crate:** `anomaly-rune-ui` (built on `rune_headless::Dialog` focus shield + Rune's `.modal_handler()` / `.modal_trap()` / `.modal_scope()` / `.focus_return()` El APIs)
- **What it is:** the one modal shell. Header (optional tinted emblem, title, description) + scrolling body + footer band on a hairline/tray. Default button closes; Escape and outside-press close (non-alert); `ModalPanel::alert` = `role="alertdialog"` + `click_outside(false)`. Rises over a fading scrim; `field_error()` folds a form error open under a field on the `motion::FOLD` spring.
- **API (verified):**

```rust
use anomaly_rune_ui::{ModalPanel, ModalSheet, ModalWidth, ScrimBounds, Tone, Button, ButtonTone, field_error};
use rune::{El, Tx, col, text};

// ── state ──
pub enum ModalKind { #[default] None, StopService, RenameStrategy }
pub struct AppState { pub modal: Option<ModalKind>, /* ... */ }

// ── panel (content) ──
let panel = ModalPanel::alert("stop-modal", "Stop the zapret service?", ModalWidth::Narrow) // 460 pt
    .description("Connections will drop until it is started again.")
    .icon(&icons::CIRCLE_EXCLAMATION, Tone::Danger)     // 34 pt emblem squircle
    .body(well_content)                                 // any El; scrolls on short windows
    .footer_lead(text("Don't ask again"))               // quiet content at footer start
    .button(Button::new("Cancel").on_press(close).build(p))
    .button(Button::new("Stop").tone(ButtonTone::Danger).on_press(|s: &mut AppState| s.stop()).build(p))
    .build(p);
// ModalWidth::Narrow=460, Medium=560, Wide=640. ModalPanel::new = role "dialog"; ::alert = "alertdialog".
// Also: .close_button(|s| close(s)) for read-and-leave sheets (e.g. a shortcuts reference).

// ── sheet (mount over scrim) ──
ModalSheet::new("modal", panel)
    .bounds(ScrimBounds::Window)        // or ContentInset (default): sidebar stays live beside modal
    .sidebar(&s.sidebar)                // optional: scrim follows live sidebar width
    .shell(s.shell)                     // optional: matches ShellStyle content frame
    .click_outside(false)               // destructive confirms
    .close_disabled(s.updating)         // lock Escape/outside dismissal while async runs
    .focus_return("stop-button")        // focus goes back here on close
    .on_close(close)                    // or .on_close_tx(|s, tx| ...)
    .mount(p, &mut layer);

// ── form field error ──
col().key("name").child(label).child(input)
    .child(field_error(p, "name-error", s.name_error.as_deref()))
```

- **Reference wiring:** `apps/showcase/src/panes/modals.rs` (confirm/form/reference modals + `mount()`), `apps/showcase/src/main.rs:21-22` ("Escape dismissal for modals and the palette is handled natively by Rune's `.modal(...)`").
- **Porting feasibility: LOW.** Dep present. ZYD's "remove service confirmation" and any "apply strategies & restart" flow map 1:1 onto `ModalPanel::alert`. Note: ZYD's window is borderless with a custom titlebar — `ScrimBounds::Window` is the safe default there; `ContentInset` assumes the SettingsShell content panel (§6.1).
- **Caveats:** none dependency-wise. `ModalSheet` wants a `Paint` from anomaly-rune-ui's theme (§4) — ZYD already builds one.

### 2.2 `Dialog` — rune-kit's general-purpose dialog widget

- **Repo/path:** rune → `crates/rune-kit-core/src/overlays/dialog/builder.rs` (+ headless machine in `crates/rune-headless/src/dialog.rs`)
  (https://github.com/anomalyco/rune/blob/fe9b5cfd5409a32d66958d3ecad4645197ae2c75/crates/rune-kit-core/src/overlays/dialog/builder.rs)
- **Crate:** `rune-kit` (no feature gate)
- **API (verified):**

```rust
use rune_kit::{Dialog, Kit};

Dialog::new("import", "Import strategies")     // or Dialog::alert(key, title) = alertdialog + click_outside(false)
    .open(s.import_open)
    .description("Pick a .dat list to import")
    .child(body_el)                            // body content (repeatable)
    .footer(row().child(cancel).child(ok))     // footer band El
    .header_action(icon_button)                // accessories on the title line
    .width(520.0).height(400.0)                // or .fit()
    .body_padded(true).body_scrollable(true)
    .movable(s.dialog_at, |s: &mut App, at| s.dialog_at = at)   // drag by header, clamped on-screen
    .resizable(...)
    .modal(true)                               // false = no scrim/trap, window stays interactive
    .modal_scope("panel")                      // isolate to a container key
    .focus_return("import-button")
    .close_disabled(s.busy)
    .on_close(|s: &mut App| s.import_open = false)
    .on_close_tx(|s, tx| ...)
    .on_key(|s, ev, tx| ...)                   // dialog-level key handling
    .build(k, &mut layer);                     // pushes scrim+panel into layer
```

Headless primitive underneath: `rune_headless::Dialog` / `dialog_focus_shield()` (keeps focused controls active on empty-area presses), `dialog_key(key)`, `dialog_layer_key(key)`.
- **Porting feasibility: LOW.** Good complement to §2.1: rune-kit's `Dialog` is the *generic* OpenCode-styled dialog (movable/resizable, kit-themed); anomaly's `ModalPanel/ModalSheet` is the *designed* Anomaly modal (emblem, footer tray, fold-in errors). For ZYD's Anomaly look, prefer §2.1; for a draggable utility dialog, §2.2.

### 2.3 `Drawer` / `Sheet` — side sheets (feature-gated)

- **Repo/path:** rune → `crates/rune-kit-core/src/overlays/drawer/` and `overlays/sheet/`; headless machines in `crates/rune-headless/src/drawer.rs`, `sheet.rs`
- **Crate:** `rune-kit` behind **`extra-widgets`** — **already enabled in ZYD** (`Drawer, DrawerConfig, DrawerState…`, `Sheet, SheetConfig, SheetDetent…` are all `#[cfg(feature = "extra-widgets")]`).
- **Use case:** a slide-in panel (e.g. a strategy details inspector beside the main pane) instead of a centered modal.
- **Porting feasibility: LOW** (no Cargo.toml change). Verify exact builder names at use-site; they follow the `*State` + `.build(k, &mut layer)` kit pattern.

### 2.4 `ConfirmButton` / `ConfirmState` — confirm-in-place for destructive actions ⭐ RECOMMENDED

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/confirm_button.rs`
  (https://github.com/anomalyco/anomaly-rune-ui/blob/c173ff532bf40f114d5deabdd90ddb261b7c2934/crates/anomaly-rune-ui/src/confirm_button.rs)
- **Crate:** `anomaly-rune-ui`
- **What it is:** first press arms the button; second press within `ARMED_SECS` (4.0 s) confirms. Armed, it widens on a spring into a danger pill, label rolls "Remove service" → "Confirm remove?". Disarms on its own, on Escape, on focus loss. Host keeps a `ConfirmState` and ticks it from `poll`.
- **API (verified):**

```rust
use anomaly_rune_ui::{ConfirmButton, ConfirmState};

// state: pub remove_state: ConfirmState   (Default)
ConfirmButton::new("remove", "Remove service", s.remove_state, |s: &mut AppState| &mut s.remove_state)
    .confirm_label("Confirm remove?")
    .danger_at_rest(true)          // optional: red from the start
    .disabled(s.service_installed == false)
    .on_confirm(|s: &mut AppState, tx| { s.remove_service(); /* toast here */ })
    .build(p);

// AppSpec poll hook:
poll: Some(|s: &mut AppState, now: f64, _tx| s.remove_state.tick(now)),
// ConfirmState: arm(now, tx), disarm() -> bool, tick(now) -> bool, press(now, tx) -> bool, is_armed()
```

- **Why for ZYD:** `src/ui/views.rs` already hand-rolls a `pending_remove_confirmation` state with color-swap buttons (lines ~95-100). `ConfirmButton` replaces that with a polished, a11y-announced, self-disarming pattern — and it's the documented Anomaly way ("Delete is a ConfirmButton", README.md:27).
- **Porting feasibility: LOW.**

### 2.5 `DecisionCard` — approve/deny sheet (niche)

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/decision.rs` (+ `fact_row.rs`: `FactRow`, `SecretRow`, `OtpRow`, `format_otp_code`)
- **Crate:** `anomaly-rune-ui`
- **What it is:** floating sheet that asks approval/denial of a program action: emblem+title+status pill header, *verified facts* on a lifted card, *unverified claims* sunk in a recessed well, optional candidates, `SettleGuard` (keeps approval off for `DEFAULT_SETTLE_SECS` so a held Return never answers it).
- **Zapret fit:** overkill for v1, but `FactRow`/`SecretRow` are useful for a Diagnostics pane (showing service facts, masked secrets). `SettleGuard` pattern is worth stealing for "Apply & restart service" safety.
- **Porting feasibility: MEDIUM** (needs understanding of `SettlePhase`/`SettleEvent` machines; tests in `decision_tests/`).

---

## 3. Keyboard shortcuts

### 3.1 `AppSpec::on_key` + `El::on_key` — the simple, zero-dependency path ⭐ RECOMMENDED FIRST STEP

- **Repo/path:** rune → `crates/rune/src/flat_core/mod.rs` (`AppSpec.on_key: Option<fn(&mut S, &KeyEvent, &mut Tx) -> bool>`), `crates/rune-el/src/el/...` (`El::on_key`, `on_key_any`, `on_key_preview`, `on_key_up`, `on_escape`)
  (https://github.com/anomalyco/rune/blob/fe9b5cfd5409a32d66958d3ecad4645197ae2c75/crates/rune/src/flat_core/mod.rs)
- **Crate:** `rune` (always available; `KeyboardDispatch::Batched|Immediate` tunable per window)
- **API (verified — this is literally how the anomaly showcase does it, `apps/showcase/src/main.rs:23-52`):**

```rust
use rune::{Key, KeyEvent, Tx, AppSpec};

fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let plain = !ev.mods.shift && !ev.mods.alt;
    // Ctrl+K (mod = Ctrl on Windows, Cmd on macOS) toggles the command palette
    if ev.is_command('k') && plain {
        if s.modal.is_none() { s.palette.toggle(); tx.instant(); }  // keyboard-summoned overlays: instant
        return true;
    }
    // Ctrl+1..5 switch sections
    if s.modal.is_none() && !ev.mods.shift && !ev.mods.alt
        && let Key::Command(digit) = ev.key
        && let Some(section) = Section::from_digit(digit) {
        s.go(section);
        return true;
    }
    false  // not handled → bubbles
}

AppSpec { on_key: Some(on_key), poll: Some(poll), ..AppSpec::new(/*...*/) }
```

Element-level: `El::on_key(|s, ev, tx| -> bool)`, `on_key_any(|ev, tx| -> bool)` (state-independent), `on_key_preview` (pre-handling), `on_key_up`, and `El::on_escape(|s, tx| …)` (`rune-el/src/el/modal.rs:91`) for per-element Escape. Modals/palette already handle their own Escape natively via `.modal_handler()`/`.modal_trap()`.
- **Porting feasibility: TRIVIAL.** No new deps, no state machines. This alone delivers ZYD's "keyboard shortcuts: NOT yet implemented" for section switching (Ctrl+1..5), palette open, etc.

### 3.2 `Keymap` + `El::on_action_id` — declarative, focus-scoped, conflict-checked ⭐ RECOMMENDED FOR v2

- **Repo/path:** rune → `crates/rune-el/src/input/keymap.rs` (+ `keymap/binding.rs`, `bindings.rs`, `machine.rs`, `sequence.rs`, `predicate.rs`), re-exported at `rune::Keymap` etc. under `full-runtime` (rune/src/lib.rs:581-585). Tx side: `crates/rune-el/src/el/tx/keymap.rs`; El side: `crates/rune-el/src/el/handlers/keymap.rs`.
  (https://github.com/anomalyco/rune/blob/fe9b5cfd5409a32d66958d3ecad4645197ae2c75/crates/rune-el/src/input/keymap.rs)
- **Crate:** `rune` — **available to ZYD today** (`uber-shaders` ⇒ `full-runtime` ⇒ keymap module compiled).
- **What it is:** declarative keymap mapping single- and multi-keystroke `KeySequence`s to string command IDs under optional `KeyPredicate` guards; precedence rules (explicit priority > deeper focus context > conditional over global > predicate specificity > registration order); exact/prefix conflict detection; `ChordMachine` pending-sequence state for multi-stroke chords (e.g. `Ctrl+K Ctrl+S`); 1.0 s chord timeout replays buffered keys.
- **API (verified):**

```rust
use rune::{Keymap, Tx, El};

// ── build & install (e.g. once at startup, or when a pane changes) ──
let keymap = Keymap::new()
    .bind("mod+k", "palette.open")                       // panics on bad spec (debug)
    .try_bind("mod+shift+p", "palette.open")             // fallible, for user config files
    .bind_alternatives("mod+shift+f, ctrl+shift+f", "logs.find")  // comma = alternatives
    .bind_when("escape", "modal.open", "modal.close")    // only when KeyContext tag "modal.open" set
    .bind_action::<SaveAction>("mod+s");                 // typed Action (const ID: &str)
tx.set_keymap(keymap);          // installs/replaces window keymap; tx.clear_keymap() removes

// ── handle actions on elements (bubble focused → root; true consumes) ──
el().key("root")
    .key_context("Settings")                            // tag for bind_when guards
    .key_context_kv("section", "service")               // kv context
    .on_action_id("nav.service", |s: &mut AppState, _tx| { s.go(Section::Service); true })
    .on_action_id("palette.open", |s: &mut AppState, tx| { s.palette.open(); tx.instant(); true });

// ── fire actions from anywhere (menu item, palette row, toolbar) ──
tx.dispatch_action("nav.logs");        // or tx.dispatch_typed_action::<A>()

// ── UI helpers ──
tx.is_action_available("nav.service");          // gray out menu items with no handler
tx.shortcut_label("palette.open");              // "Ctrl+K" display string for a menu row
tx.pending_key_sequence();                      // chord prefix in flight, for pending-UI feedback
tx.has_key_context("modal.open");
```

- **OpenCode comparison:** desktop wraps this in `opencode_ui::keymap` (`Bind`, `KeymapHost`, user overrides in `apps/desktop/src/shell/input/keymap.rs`) plus a declarative `TABLE` of `(Bind, Phase, Target)` entries (`shortcuts.rs`: `WindowAccelerator / BeforePlugins / AfterPlugins / Global` phases, duplicate binds fail to compile). That wrapper lives in **opencode-ui (blocked)**; the rune `Keymap` underneath is fully usable. ZYD's equivalent: a `const TABLE: &[(&str /*action*/, &str /*spec*/, fn)]` + a validate-at-startup pass — cheap to imitate without opencode-ui.
- **Porting feasibility: MEDIUM.** More machinery than §3.1, but it's the *correct* substrate for a user-customizable keymap (ties directly into §3.4 recorder + §3.5 global shortcuts + menu shortcut labels). No new deps.

### 3.3 `rune::Shortcut` / `Chord` / `Keybind` — accelerator parsing & display

- **Repo/path:** rune → `crates/rune-el/src/shortcuts/parse.rs` (`Shortcut: FromStr`, `"mod+k"`, aliases cmd/win/meta/ctrl/alt/shift/super, physical US positions), `crates/rune-el/src/input/chord.rs` (`Chord`, `ChordMod`, `KeyPlatform`, `Keybind` — `full-runtime`), `crates/rune-el/src/shortcuts/keys.rs` (`Shortcut::keycaps() -> Vec<String>`)
- **Crate:** `rune` (available via `full-runtime`).
- **Use:** parse user-entered/serialized chords (`"ctrl+alt+z".parse::<Shortcut>()`), render them as keycap legends (`keycaps()`), platform-aware `mod` resolution. Used by §3.4 recorder, §3.5 global shortcuts, and anomaly's `keycaps::chord(p, key, size, &shortcut)`.
- **Porting feasibility: TRIVIAL** (types only).

### 3.4 `ShortcutRecorder` + `keycaps` — record & display shortcuts ⭐ for a Settings › Shortcuts pane

- **Repo/path:**
  - visual: anomaly-rune-ui → `crates/anomaly-rune-ui/src/shortcut_recorder.rs` + `keycaps.rs`
  - capture machine: rune → `crates/rune-headless/src/shortcut.rs` (`ShortcutRecorderState`, `ShortcutRejection`, `shortcut_error_message`, `shortcut_rejection_message`)
  (https://github.com/anomalyco/anomaly-rune-ui/blob/c173ff532bf40f114d5deabdd90ddb261b7c2934/crates/anomaly-rune-ui/src/shortcut_recorder.rs)
- **Crates:** `anomaly-rune-ui` + `rune-headless` (both already deps; ZYD's `rune-kit` `extra-widgets` also exposes a kit-level `ShortcutRecorder`).
- **What it is:** press it (or focus + Enter/Space) to listen; held modifiers sink into a 3D keycap tray; a key proposes the chord; Escape cancels, Backspace clears. Handles key-repeat/release swallowing, modifier-requirement checks, refusal retention, focus-loss cancellation, assertive SR announcements. `Reserved` lists chords that are off-limits (e.g. the palette's own `mod+k`).
- **API (verified):**

```rust
use anomaly_rune_ui::{ShortcutRecorder, ShortcutRecorderState, Reserved, keycaps, KeySize};
use rune::Shortcut;

// state: pub quit_rec: ShortcutRecorderState   (Default; .begin() to start capturing, see showcase main.rs:101)
ShortcutRecorder::new("quit-rec", &s.quit_rec, |s: &mut AppState| &mut s.quit_rec)
    .field(200.0)                       // or .inline(); .size(KeySize::Small|…); .label("Quit")
    .reserved(Reserved::new().with_spec("mod+k", "command palette"))
    .on_validate(|_s, next: Option<&Shortcut>, _tx| Ok(()) /* or Err(ShortcutRejection) */)
    .on_change(|s: &mut AppState, next: Option<&Shortcut>, _tx| {
        s.keybinds.quit = next.cloned();  // persist
        Ok(())                            // Err(ShortcutError) keeps capturing
    })
    .build(p);

// display-only keycaps:
keycaps(p, "quit-keys", KeySize::Small, &["Ctrl", "Shift", "Q"])   // tray of caps
keycap(p, "k", "K", KeySize::Small, false)                          // single cap
keycaps::chord(p, "row-keys", KeySize::Small, &shortcut)            // from a parsed Shortcut
```

Also `SettingsRow::description_or_problem(&recorder_state, "desc")` shows a recorder's refusal in danger tone under a settings row (settings.rs:107).
- **Porting feasibility: LOW-MEDIUM.** Deps present. Pairs with §3.2 (recorder output feeds `Keymap::try_bind`) and §3.5 (register the chosen global accelerator).

### 3.5 Global system-wide shortcuts (`App::global_shortcut`) ⭐ ideal for the tray app

- **Repo/path:** rune → `crates/rune-host/src/app/shortcuts.rs` (`App::global_shortcut`, `_named`, `_hold`, `_hold_named`), `crates/rune-host/src/app/handle.rs:453` (`AppHandle::register_shortcut` / `unregister_shortcut`), `crates/rune-host/src/app/handle.rs` (`take_shortcut_errors`), native backends in `crates/rune-shell/src/shortcuts/` (**Windows: `windows.rs` — `RegisterHotKey` + `WM_HOTKEY` on winit's thread; `WH_KEYBOARD_LL` only when hold/release or double-press shortcuts are registered**). Example: `crates/rune/examples/shortcut_probe.rs`.
  (https://github.com/anomalyco/rune/blob/fe9b5cfd5409a32d66958d3ecad4645197ae2c75/crates/rune-host/src/app/shortcuts.rs)
- **Crate:** `rune` — **available to ZYD's current feature set** (`full-runtime` ⇒ `dep:rune-shell`; `pub mod shortcuts` in rune-shell is not behind `desktop-shell`).
- **API (verified from shortcut_probe.rs):**

```rust
use rune::{App, AppSpec, Tx};

let app = App::new(spec)
    // fires on the app thread with &mut S + &mut Tx, even windowless:
    .global_shortcut("ctrl+alt+z", |s: &mut AppState, tx| { s.toggle_window_visible(); tx.animated(); })
    .window_options(/* borderless, as today */);

// runtime register/unregister + error surfacing:
let handle = app.handle();
let id = handle.register_shortcut("ctrl+alt+f11".parse().unwrap(), |_, _| {}).unwrap();
handle.unregister_shortcut(id).unwrap();
let errors = handle.take_shortcut_errors();   // e.g. ShortcutError::Conflict — show a toast!
```

- **Zapret fit:** a tray utility lives or dies by its global hotkey (show/hide window, pause/resume zapret). Handler runs on the state thread — no threading work. Conflict errors should surface as a Danger toast (§1.1).
- **Porting feasibility: LOW.** Caveat: verify at integration time that the Windows backend links under ZYD's exact feature set (it needs `rune_win32` + winit platform scancode APIs, both already in the tree since ZYD renders windows); `register_shortcut` returns `Result` precisely because native registration can fail.

---

## 4. Theme switching (light/dark)

### 4.1 The three-layer mechanism ⭐ RECOMMENDED (all existing deps)

**Layer 1 — app/window state + view painting (anomaly-rune-ui):**
- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/theme.rs` (`Paint::from_cx`, `kit(dark, profile)`, `build()`); showcase wiring `apps/showcase/src/main.rs:61-65,84-85` + `chrome.rs:168-175`.
- **Pattern (verified):** app state holds `dark: Option<bool>` (`None` = follow OS). The view does:

```rust
use anomaly_rune_ui::{Paint, DensityProfile, Segmented};

fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let p = Paint::from_cx(cx, s.dark, DensityProfile::Utility);
    //           ^^^^^^^^ None → cx.system_dark(); Some(b) → forced
    // p.dark(), p.text(), p.muted(), p.k (the &'static Kit) …
}

// Appearance control (showcase chrome.rs:168-175 — copy this):
Segmented::new("appearance", &["Light", "Dark"], s.dark.map(usize::from))
    .label("Appearance")
    .on_pick(|s: &mut AppState, index, tx: &mut Tx| {
        s.dark = Some(index == 1);
        tx.set_color_scheme(if index == 1 { ColorScheme::Dark } else { ColorScheme::Light });
        tx.instant();   // theme swap lands in one frame, no cross-fade shimmer
    })
    .build(p);
```

`Paint::from_cx` also reads display scale, responsive breakpoints (`ShellLayout::measure`) and Reduce Motion from `cx` (theme.rs:376-382). `DensityProfile::{Utility, Vault, Workspace}` is a second, independent density axis (showcase puts both switches in the sidebar foot).

**Layer 2 — native chrome (rune):**
- **Repo/path:** rune → `crates/rune-el/src/window/color_scheme.rs` (`ColorScheme::{System, Light, Dark}`), `App::color_scheme()` at launch, `Tx::set_color_scheme()` per-window at runtime, `AppHandle::set_color_scheme()` app-wide, `WindowHandle::set_color_scheme`.
  (https://github.com/anomalyco/rune/blob/fe9b5cfd5409a32d66958d3ecad4645197ae2c75/crates/rune-el/src/window/color_scheme.rs)

```rust
use rune::ColorScheme;
let app = App::new(spec).color_scheme(ColorScheme::System);   // launch default
// later, from any handler:
tx.set_color_scheme(ColorScheme::Dark);   // latched last-wins, coalesced wakes (window_requests_tests.rs:38)
```

This drives native surfaces (titlebar/scrollbars/menus/background) — ZYD's borderless window cares less, but scrollbars & native dialogs do.

**Layer 3 — OS appearance tracking (rune):**
- `cx.system_dark()` (`rune-el/src/runtime/cx.rs:638`): current OS preference; **a change re-runs the view and its memos** — so `dark: None` + `Paint::from_cx` gives free live system-theme following with zero polling. Related: `cx.system_contrast()`, `cx.system_increased_contrast()`, `cx.is_reduced_motion()`, `cx.transparency_reduced()` (all re-run the view on change).
- **OpenCode's production pattern** (`packages/desktop/apps/desktop/src/workspace/windows/settings_sync.rs:8-21,97-99`): settings hold a `Scheme`, `apply_settings_diff` calls `tx.set_color_scheme(scheme.color_scheme()) + tx.instant()`, and `sync_color_scheme` propagates across all open windows. Single-window ZYD only needs the first half.

### 4.2 Theme data (rune-theme-opencode)

- **Repo/path:** rune → `themes/opencode/src/lib.rs`: `kit(dark) -> &'static Kit`, `theme(dark) -> &'static Theme`, `brand(dark)`, `ember(dark, step)`, `scale(name, dark, step)`, `FONTS`/`FAMILIES` (Inter + IBM Plex Mono), `GLYPHS`, `THEME` (theme.json), plus `icons`/`app_icons`/`file_icons`/`tree_icons`/`provider_icons` catalogs.
- **Note for ZYD:** `AppSpec` has `fonts: &'static [&'static [u8]]` and `families: (&str, &str)` fields (flat_core/mod.rs) — the showcase sets `fonts: rune_theme_opencode::FONTS, families: rune_theme_opencode::FAMILIES` (main.rs:194-195). **ZYD's AppSpec doesn't set these today** — adding them makes Inter/Plex Mono actually render instead of fallback fonts. One-line win.
- **Porting feasibility: TRIVIAL.** anomaly-rune-ui's `theme::build()` already layers Anomaly status colors over `rune_theme_opencode::kit(dark)` — ZYD gets both appearances the moment `s.dark` exists.

---

## 5. Status indicators, pills, segmented controls, pickers

### 5.1 `StatusPill` (already used — full API documented here)

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/status_pill.rs`
- **API (verified):** `StatusPill::new(label).tone(Tone::{Muted,Neutral,Accent,Success,Warning,Danger}).dot(bool).tabular(bool).compact(bool).key(k).build(p)` — 20 pt regular / 16 pt compact; dot = 6 pt role signal; tabular for counts that change in place. `PillColors::of(p, tone)` exposes the materials if ZYD wants to paint custom pills.
- **Zapret uses:** `Running`/`Stopped`/`Beta` pills in the sidebar & service row; compact tabular count for log entries (already in ZYD's status bar).

### 5.2 `Paint::dot` / `Paint::pulsing_dot` — status dots ⭐ for "service live"

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/theme.rs:528-545`
- **API:** `p.dot(Tone::Success)` = metric-sized round dot in the role's mark color (a11y-hidden decoration); `p.pulsing_dot(Tone::Success)` = same, **breathing** opacity 1.0↔0.45 every 2 s (`LoopSpec::opacity(2.0, 0.0, 1.0, 0.45)`), full opacity under Reduce Motion.
- **Zapret fit:** exactly the "zapret is listening right now" indicator next to the service status; replaces the emoji 🔄/⏳ hacks in `views.rs`.

### 5.3 `Segmented` (anomaly) / `SegmentedControl` (rune-kit)

- **anomaly:** `crates/anomaly-rune-ui/src/segmented.rs` — liquid-metal sliding pill: `Segmented::new(key, &["Light","Dark"], Some(sel)).label("Appearance").width(Some(w)).fit().compact(bool).disabled(b).segment_disabled(i, b).segment_help(i, help).on_pick(|s, index, tx| …).build(p)`; arrow keys/Home/End/Space/Return pick in-frame; `labels_fit(p)` for responsive tightening (showcase chrome.rs:153-165 shows the density-switch pattern with `tx.instant()` on profile change).
- **rune-kit:** `crates/rune-kit-core/src/controls/segmented.rs` — `SegmentedControl::new(&labels, selected).key(k).segment_key(i,k).icon(i, glyph).icons(&[...]).trailing(i, el).help(i, text).shortcut(i, "Ctrl+K").as_tabs().scrolls(b).segment_active_fill/ink/border(i, color).on_pick(|s, i, tx| …).build(k)`; `on_pick` requires `Fn + Clone`.
- **Zapret fit:** strategy mode selection (Fake/DSPM/Auto), appearance switch, density switch, log filter (All/Info/Warn/Error).
- **Feasibility: LOW** (both crates present).

### 5.4 `Picker` / `PickerState` / `PickerOption` — floating listbox choice

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/picker.rs` (+ `picker/state.rs`)
- **API (verified):**

```rust
use anomaly_rune_ui::{Picker, PickerOption, PickerState, PickerStyle};

// state: pub visibility_picker: PickerState   (Default)
let options = [
    PickerOption::new("auto", "Automatic").detail("Recommended"),
    PickerOption::new("manual", "Manual"),
    PickerOption::new("locked", "Locked").disabled(true),
];
Picker::new("strategy-mode", &options, Some(current_id), &s.picker, |s: &mut AppState| &mut s.picker)
    .style(PickerStyle::Inline)        // quiet pill for settings rows; ::Field = bordered form field
    .placeholder("Choose…").label("Mode")
    .placement(Side::Bottom, Align::Start)
    .min_width(160.0)
    .on_choose(|s: &mut AppState, id, tx| { s.set_mode(id); })
    .build(p, &mut layer);             // trigger returned; listbox pushed to layer (mount AFTER any modal that holds it)
// keyboard: open_from_keyboard(&options, Some(current)), select_next(&options), … (picker/state.rs)
```

Full keyboard nav (arrows/Home/End/type-ahead), focus return, flip/clamp anchoring, `SurfaceLevel::Floating` glass. For settings rows there's also the simpler `SettingsSelect` (§6.3).
- **Feasibility: LOW.**

### 5.5 `Callout` — quiet status notes (replaces ZYD's error rows)

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/callout.rs`
- **API:** `Callout::info/success/warning/danger(key, title)` or `Callout::new(key, tone, title)`, `.description(copy)`, `.icon(glyph)`, `.role(r)`, `.build(p)`. A few percent of the role color over the card + top-lit rim + role ink; sits on the card edge.
- **Zapret fit:** `views.rs::build_error_message` (emoji ❌ + red bar) → `Callout::danger("err", err)`. Loading row (⏳) → `Callout::info` + `p.pulsing_dot` or a rune-kit `Spinner` (§8.5).
- **Feasibility: TRIVIAL.**

### 5.6 `PermissionChecklist` / `PermissionRow` / `PermissionStatus` (niche but relevant)

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/permissions.rs`
- **What it is:** checklist rows: what each OS permission is for, where it stands (`Pending/Waiting/Granted/…`), and the one thing to do about it; fixed-width right rail; live `Waiting` row breathes.
- **Zapret fit:** a "Service readiness" checklist on Diagnostics (service installed? driver present? admin rights? firewall rule?) — same visual grammar, repurposed.
- **Feasibility: MEDIUM** (component is permission-specific in wording; `PermissionRow` layout + `PermissionStatus` machine are the reusable parts).

---

## 6. Settings shell / sidebar navigation

### 6.1 `SettingsShell` + `ShellStyle` + `SidebarState` + `NavItem` ⭐ RECOMMENDED (replace hand-rolled sidebar)

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/settings.rs` + `settings/shell.rs`, `settings/shell_style.rs`, `settings/sidebar.rs`, `settings/nav.rs`, `settings/controls.rs`
  (https://github.com/anomalyco/anomaly-rune-ui/blob/c173ff532bf40f114d5deabdd90ddb261b7c2934/crates/anomaly-rune-ui/src/settings/shell.rs)
- **Crate:** `anomaly-rune-ui`
- **What it is:** a responsive settings window shell: resizable, collapsible sidebar (≥ 800 pt, drag between `SIDEBAR_MIN=180` and `SIDEBAR_MAX=380` on `SIDEBAR_SPRING`) beside a content pane; compact horizontal top bar below 800 pt; rows stack controls under copy below 520 pt (`ShellLayout`, `layout.rs`). Header hairline fades in on scroll; overlay scroll bar only while scrolling/near edge; rides scroll through live values (no view rebuild). Three frames: `ShellStyle::{FloatingPanel (default), FlushHairline, FloatingSidebar}`.
- **API (verified — showcase chrome.rs:14-56, 121-144 is the full wiring reference):**

```rust
use anomaly_rune_ui::{SettingsShell, NavItem, SidebarState, ShellStyle, nav_group, page, WINDOW, StatusPill, Tone};

// state:
pub struct AppState {
    pub sidebar: SidebarState,        // SidebarState::new(240.0); .toggle(); .drag(&Drag); .set_width(w)
    pub shell: ShellStyle,            // user-selectable frame
    pub section: Section,             // ZYD's existing enum
}

// view:
let mut shell = SettingsShell::new(section.title(), body);   // body = page(p, key, sections) (§6.3)
shell = shell
    .style(s.shell)
    .head(identity_row)                    // app mark + name at sidebar top
    .head(search_bar.mb(6.0))              // §6.4 settings search
    .compact_head(compact_controls)        // shown < 800 pt
    .nav(nav_items)                        // Vec<El> of NavItem/nav_group
    .foot(sidebar_foot)                    // appearance/density switches + version
    .compact_foot(compact_foot)
    .action(header_button)                 // controls at pane header end
    .scroll_y(s.scroll_y)                  // restore scroll position
    .sidebar(&s.sidebar, |s: &mut AppState| &mut s.sidebar);  // live resize handle + toggle
let window = shell.build(p);

// nav items (chrome.rs:123-133):
let item = |section: Section| {
    let mut i = NavItem::new(format!("nav-{}", section.key()), section.icon(), section.title())
        .selected(s.section == section)
        .shell(s.shell)
        .on_press(move |s: &mut AppState| s.go(section));
    if section == Section::Logs && s.unread > 0 {
        i = i.trailing(StatusPill::new(s.unread.to_string()).tone(Tone::Warning).tabular(true).compact(true).build(p));
    }
    i.build(p)
};
let nav = vec![
    nav_group(p, "grp-main", "Zapret"),
    item(Section::Service), item(Section::Strategies),
    nav_group(p, "grp-app", "Application"),
    item(Section::Settings), item(Section::Diagnostics), item(Section::Logs), item(Section::About),
];
```

- **Window sizing:** `WINDOW = { size: (980, 680), min: (520, 480) }` (theme.rs:188) — ZYD currently opens 900×650 borderless; either keep its own size (shell is size-agnostic) or adopt WINDOW. The traffic-lights geometry (`TRAFFIC_LIGHTS_END=85`) is macOS chrome; on Windows it just reserves header space — harmless.
- **ZYD-specific note:** ZYD has a custom titlebar + status bar around its sidebar/content. Options: (a) drop the custom titlebar and let SettingsShell own the window (showcase style, `Chrome { full_size_content: true, drag_regions: true }`), or (b) keep the titlebar and use only `NavItem`/`SidebarState` inside the existing `row()`. (a) is less code and gets resize/collapse/compact for free.
- **Feasibility: MEDIUM** (largest single refactor, but every piece is a drop-in from an existing dep; showcase = copy-paste reference).

### 6.2 `SidebarState` details

- `SIDEBAR_MIN=180`, `SIDEBAR_MAX=380`, `SIDEBAR_SPRING=Spring::new(0.3, 0.0)`, `COLLAPSED_SLOT`, `TRAFFIC_LIGHTS_END=85`. Methods: `new(width)`, `toggle()`, `set_width(w)`, `is_dragging()`, `drag(&Drag)`, `drag_in(&Drag, p, style)`, `panel_left()`, `room(p)` / `room_in(p, style)` (content width the foot controls get — showcase chrome.rs:147-149).
- Modal integration: `ModalSheet::sidebar(&s.sidebar)` makes a `ContentInset` scrim start at the live sidebar edge (modal.rs:445-448).

### 6.3 `SettingsRow` / `SettingsCard` / `SettingsSection` / `page` (already used — full API)

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/settings.rs`
- **Full row API (verified, settings.rs:50-171):** `SettingsRow::new(key, title)` + `.icon(&glyph)` (16 pt, shared icon spine) + `.tag(el)` (chip after title: "Beta", a count) + `.description(copy)` / `.status(copy, tone)` / `.problem(copy)` (muted/toned/danger line under title) + `.description_or_problem(&recorder_state, desc)` + `.disabled(b)` + `.highlighted(b)` (search jump flash) + `.control(el)` (≤2 trailing controls) + `.switch(on, |s, on| …)` / `.switch_tx` (accessible switch, only the switch takes pointer/focus) + `.on_press(|s| …)` / `.on_press_tx` (whole row = button) + `.link(|s, tx| …)` (role=link + chevron) / `.link_handler`.
- `SettingsCard::new(key).row(el)/.rows(iter)` — hairline-divided capsule; `SettingsSection::new(key, title).caption(c)/.accessory(el)/.row(el)/.below(el)`; `page(p, key, sections)` = sections `section_gap` apart, `Transition::none()` (pane swap never cross-fades — settings.rs:450-452); `section_header(p, title, accessory)`, `caption(p, copy)`.
- `SettingsDisclosure::new(key, title, open)` — feathered collapsible card of rows (`DISCLOSURE_SPRING=0.26`, `DISCLOSURE_FEATHER=12`); `.icon`, `.summary`, `.row(s)`, `.on_toggle(_tx)`.
- **ZYD note:** already using SettingsSection/SettingsRow — upgrade path: give every row an `.icon()` from `rune_theme_opencode::icons`, move service status into `.status(text, tone)`, and use `.problem()` for zapret failures instead of separate error bars.

### 6.4 `SettingsSearch` / `SettingsSearchState` / `SettingEntry` — inline filter + jump-to-row

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/settings_search.rs` (+ `palette::rank`/`highlight` fuzzy engine)
- **API (verified):**

```rust
use anomaly_rune_ui::{SettingsSearch, SettingsSearchState, SettingEntry, FLASH_SECS};

// state: pub search: SettingsSearchState (Default)
let entries = vec![
    SettingEntry::new("service", "Service", "autostart", "Launch at login")
        .description("Start zapret with Windows")
        .keywords(&["windows", "boot"]),
    // …one per searchable row across panes
];
SettingsSearch::new("settings-search", &s.search, &entries,
        |s: &mut AppState| &mut s.search,
        |s: &mut AppState, pane_key, _row_key, _tx| s.go_by_key(pane_key))   // jump handler
    .placeholder("Filter…")
    .fluid(140.0, 240.0)                       // compact top-bar variant
    .quick_jump(&["Ctrl", "K"], open_palette)  // tidy head row shared with the ⌘K trigger
    .build(p, &mut layer);

// row flash on arrival:
SettingsRow::new("autostart", "Launch at login").highlighted(s.search.is_highlighted("autostart"))
// state machine: filter_settings(&entries, query) -> Vec<SettingHit>; .step(by, count); .tick(now) in poll; .flash_row(key, tx)
```

- **Feasibility: MEDIUM** (needs the entries table + jump wiring; visual parts are free).

---

## 7. Updater UI

### 7.1 The OpenCode Desktop updater-progress pattern (PATTERN → reimplement on §1.1)

- **Repo/path:** opencode → `packages/desktop/apps/desktop/src/surfaces/updater_progress.rs` (+ `surfaces/updater.rs`, `web_updater.rs`, host adapter `shell/chrome/status_toast.rs`)
  (https://github.com/anomalyco/opencode/blob/dev/packages/desktop/apps/desktop/src/surfaces/updater_progress.rs)
- **Crate:** depends on `opencode_feature_updater` + `opencode_ui::toast` — **blocked for ZYD; take the design, not the code.**
- **The design (verified from source, lines 1-14 doc + Watch machine + progress_entry + result_entry):**
  1. **"Check for Updates" pushes ONE persistent toast** (`Entry { loading: true, .. }`) that **updates in place** as the check progresses: "Checking for updates…" → "Downloading OpenCode 2.0…" with `"{done} / {total} MB · {percent}%"` + a 3 pt progress bar → "Applying update…" → "Verifying update…".
  2. **Asking again while running raises the toast to front with a pulse** (`Watch::Showing` + `Event::Requested → Effect::Raise`); a re-check never stacks a second toast.
  3. **Closing the toast doesn't cancel the check** — it runs on behind a **titlebar pill** (`Watch::Background`) reading "Updating 67%" / "Preparing…" / "Checking…"; pressing the pill re-opens the toast.
  4. **The result replaces the toast in place** (or shows a new one): `up-to-date` (✓ "You're up to date", auto-dismiss), `ready` ("Update Ready" + **Restart Now** / **Later**, persistent), `download-required` (**Download** / **Later**), `installed`, `disabled` (quiet, explains why), `error` (**Retry**, urgent assertive announce).
  5. Menu item words follow discrete phases only (Checking/Downloading/Preparing/Restart v/Download v) so the menubar rebuilds a handful of times, not per-byte.
- **Zapret mapping onto `anomaly_rune_ui::ToastHost` (feasibility MEDIUM, no blocked deps):**

```rust
// ZYD state:
pub enum UpdateWatch { #[default] Idle, Showing { ticket: u64 }, Background { ticket: u64 } }

// progress (re-push same key => coalesce + pulse = "updates in place"):
s.toasts.push(
    Toast::new(format!("Downloading zapret {v}…"))
        .description(format!("{done:.1} / {total:.1} MB · {pct}%"))
        .key("update")            // ← the coalescing key IS the in-place update mechanism
        .persistent(),
    tx);

// result:
s.toasts.dismiss(Some(id), tx);
s.toasts.push(Toast::success("Update ready")
    .description(format!("Version {v} is ready to install"))
    .action("restart", "Restart Now")   // single action; "Later" = just close (or use a ModalSheet for two buttons)
    .persistent(), tx);
// errors:
s.toasts.push(Toast::danger("Update check failed").description(err).action("retry", "Retry"), tx);
```

The titlebar pill (#3) is a small custom El in ZYD's existing `build_titlebar` (`src/ui/views.rs`) reading from the same watch state — trivial since ZYD already owns its titlebar. SHA256 verification step maps onto the "Verifying update…" line ZYD's updater already performs.

### 7.2 `AboutPane` + `UpdateStatus` + `Channel` ⭐ RECOMMENDED (About section, direct fit)

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/about.rs`
  (https://github.com/anomalyco/anomaly-rune-ui/blob/c173ff532bf40f114d5deabdd90ddb261b7c2934/crates/anomaly-rune-ui/src/about.rs)
- **Crate:** `anomaly-rune-ui`
- **What it is:** a complete About pane: app mark (or custom), name, tagline, channel pill (Stable/Beta/Dev/Nightly), copyable version (`CopyButton`), **Software update card** whose status line dissolves in place between states inside a fixed-height slot (polite live region — never jumps), optional links card, extra sections, copyright.
- **API (verified):**

```rust
use anomaly_rune_ui::{AboutPane, UpdateStatus, Channel, AboutLink, app_mark};

// state: pub update: UpdateStatus (Default = UpToDate)
AboutPane::new("Zapret GUI", env!("CARGO_PKG_VERSION"))
    .tagline("DPI bypass, system-tray simple")
    .build_id(build_str)                       // commit/build id
    .channel(Channel::Stable)
    .mark(custom_mark_el)                      // or default app_mark(p, size) / ANOMALY_MARK
    .update(s.update.clone())                  // UpdateStatus drives the row:
    .update_detail(Some("Last checked 5 min ago".into()))   // overrides the default sentence
    .update_icon(&icons::ARROW_DOWN_TRAY)      // optional row glyph
    .update_action_label("Check for Updates")  // override button label
    .on_update(|s: &mut AppState, tx| s.check_for_updates(tx))  // the row's button
    .update_row(extra_row)                     // extra rows folded into the same card (e.g. release notes disclosure)
    .links(vec![AboutLink::new("repo", &icons::CODE, "Source", "github.com/…")])
    .on_link(|s, id, tx| open_url(id))
    .extra(custom_section)
    .copyright("© 2026 …")
    .build(p);

// UpdateStatus states (about.rs:54-109):
// UpToDate ("Up to date", Success) | Checking | Downloading
// Available { version } ("Version {v} is ready to install", Accent; button "Install and Relaunch")
// Disabled { reason } (Muted, quiet) | Failed { reason } (Danger; button "Check for Updates")
```

- **Zapret mapping:** the About section becomes `AboutPane` + ZYD's existing updater states mapped onto `UpdateStatus` (`Checking`/`Downloading`/`Available{v}`/`Failed{reason}`/`UpToDate`). The dissolve-between-states slot is exactly the "update status in About" ZYD lacks.
- **Feasibility: LOW.**

### 7.3 `rune-update` — the crate ZYD already depends on (underrated)

- **Repo/path:** rune → `crates/rune-update/src/` (`lib.rs`, `model.rs`, `feed.rs` (**`GitHubReleasesFeed`**, `StaticJsonFeed`, `ElectronYamlFeed`, `AnomalyFeed`), `trust.rs` (Ed25519, key rotation), `crypto.rs`, `transport.rs` (streaming `VerifiedBodyReader`), `machine.rs` (lifecycle state machine incl. quit-consent handoff), `schedule.rs` (check cadence, focus deferral, staging backoff), `store.rs`, `handoff.rs` (`--apply-update` supervisor), `delta` (dual-magic binary delta), `apply.rs`, `authenticode.rs`, **`dialog.rs`**).
  (https://github.com/anomalyco/rune/blob/fe9b5cfd5409a32d66958d3ecad4645197ae2c75/crates/rune-update/src/lib.rs)
- **Crate:** `rune-update` — **already a ZYD dependency** (default features: `runtime, in-app, net, tar-zst, delta, sha, ed25519`).
- **`dialog.rs` (verified):** `pub fn alert(kind: Kind::{Info,Error}, title, message)` and `pub fn confirm(title, message, primary, cancel) -> bool` — **native OS message boxes** (Win32 MessageBox etc.), always off the UI thread, no-op headless. Instant "Restart/Later" confirmation without writing any modal.
- **Opportunity:** ZYD hand-rolls GitHub API + SHA256 (`src/updater.rs`). `rune-update` provides the same (releases feed + checksum + signature + delta + apply handoff + scheduling) battle-tested, and its `machine`/`schedule` states feed the §7.1/§7.2 UI directly. At minimum: adopt `dialog.rs` now (two function calls), and evaluate `feed::GitHubReleasesFeed` + `machine` as a replacement for the custom updater.
- **Caveats:** `net` pulls an HTTP stack (already in ZYD's tree via reqwest? — verify unification); Windows install path uses `authenticode`/`win-install` helpers; signature verification wants Ed25519 keys published with releases (SHA256-only is still supported via `model` checksums).

---

## 8. Other reusable widgets

### 8.1 `Button` (anomaly) — five whole materials

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/button.rs`
- **API:** `Button::new(label).tone(ButtonTone::{Neutral, Primary, Ghost, GhostMuted, Danger}).size(ButtonSize::{Regular, Small}).icon(&glyph).disabled(b).min_width(w).key(k).label(a11y).on_press(f)/.on_press_tx(f, tx).build(p)`. Primary = one per view; Danger = destructive. `Button::dress(el, p, tone, radius, live)` dresses arbitrary Els.
- **Zapret fit:** replace every hand-rolled `.fill(t.control_off).radius(8.0)` button in `views.rs` (install/remove/update buttons) — consistent rims, focus rings, press motion, a11y for free.
- **Feasibility: TRIVIAL.**

### 8.2 `CommandPalette` / `PaletteState` / `PaletteItem` — ⌘K quick jump

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/palette.rs` (+ `palette/state.rs`, `palette/rank.rs` fuzzy engine, `palette/render.rs`)
- **API (verified):**

```rust
use anomaly_rune_ui::{CommandPalette, PaletteState, PaletteItem, PaletteStep, palette_trigger};

// state: pub palette: PaletteState (Default; .open(), .toggle(), .is_open(), .push_step(step))
if s.palette.is_open() {
    CommandPalette::new(&s.palette, items, |s: &mut AppState| &mut s.palette,
            |s: &mut AppState, id, tx| run_command(s, id, tx))
        .placeholder("Jump to a section or run a command…")
        .focus_return("quick-jump")
        .width(600.0)                    // MIN 280, MAX 960
        .clear_query_on_escape(false)
        .sticky_headings(true)
        .mount(p, &mut layer);           // opens/closes in the SAME frame (no animation) — main.rs:31-33
}
// items: PaletteItem { id, title, group, subtitle: Option, icon: Option<&Icon>, keys: Vec<String>, aliases, submenu: bool }
// sidebar trigger pill: palette_trigger(p, "quick-jump", "Jump to…", &["Ctrl", "K"])
```

Keys: type to search, ↑/↓ or Ctrl+N/P/PageUp/PageDown move, Enter runs or drills into `PaletteStep`, Backspace on empty pops a step, Esc closes. Recents tracked in state.
- **Zapret fit:** 5 sections + actions (Start/Stop service, Check updates, Open logs folder) behind one hotkey — high value for a utility app.
- **Feasibility: LOW-MEDIUM** (state + item table + run dispatcher).

### 8.3 `EmptyState` — zero-data panes

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/empty_state.rs`
- **API:** `EmptyState::new(key, &glyph, "No logs yet").description("Zapret output lands here once the service runs.").action(button_el).hint(&["Ctrl", "L"]).build(p)` — 44 pt emblem well, 300 pt measure, centered.
- **Zapret fit:** Logs/Diagnostics/Strategies-empty panes.
- **Feasibility: TRIVIAL.**

### 8.4 `CopyButton` / `CopyButtonState` — morphing copy control

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/copy.rs` (built on `rune_kit::CopyButtonState`)
- **API:** `CopyButton::new(key, value, &state, |s| &mut s.copy_state).label("Copy").copied_label("Copied").compact().duration(1.2).on_copy(|s, tx| clipboard.write(value)).build(p)` — glyph morphs to check on a 0.14 s spring, holds `COPY_DURATION`, live-region announced. ZYD already deps `arboard` for clipboard.
- **Zapret fit:** copy version, copy diagnostic report, copy strategy config.
- **Feasibility: TRIVIAL.**

### 8.5 rune-kit feedback widgets — `Spinner` / `Progress` / `ProgressCircle` / `Skeleton` / `Loader`

- **Repo/path:** rune → `crates/rune-kit-core/src/feedback/` (exports at lib.rs: `pub use feedback::{Loader, Progress, ProgressCircle, Skeleton, Spinner};`) — **no feature gate**.
- **Zapret fit:** replace the ⏳ loading row with `Spinner`/`ProgressCircle`; download progress bar in the updater toast/row (`Progress`); skeleton rows while logs load.
- **Feasibility: TRIVIAL** (kit-themed; build with `&p.k`).

### 8.6 `AnsiLog` — terminal-grade log viewer (needs one Cargo.toml flag)

- **Repo/path:** rune → `crates/rune-kit-core/src/ansi_log/` (exports: `AnsiLog, AnsiLogView, AnsiLine, AnsiPalette, LogLevel, detect_log_level, detect_timestamp, …`); feature `ansi-log = []` (rune-kit-core/Cargo.toml:61 — **empty feature, zero new deps**).
- **Zapret fit:** the Logs section — zapret/winwspeedbuggy output is ANSI-colored; `AnsiLog` gives virtualized, searchable, level-detected log rendering with file-path detection (clickable). ZYD currently stores `s.logs: Vec<…>` and counts them in the status bar.
- **Action:** add `"ansi-log"` to ZYD's rune-kit features. Verify `AnsiLogView` builder names at use-site (module is `#[cfg(feature = "ansi-log")]`).
- **Feasibility: LOW-MEDIUM** (flag + wiring a log source into the widget).

### 8.7 rune-kit shell widgets (need `shell-layout` flag — also empty/dep-free)

- **Repo/path:** rune → `crates/rune-kit-core/src/shell/` — `Sidebar, SidebarHeader, SidebarRow, SidebarSection, TabStrip, SplitPane, SplitView, WindowTitlebar, MasterDetail, NavigationStack/NavigationStackState, Toolbar, Dock, Page`; headless machines in `crates/rune-headless/src/` (dock.rs, navigation_stack.rs, tab_strip.rs, split_drag.rs). Feature `shell-layout = []` (line 69 — empty).
- **Zapret fit:** only if ZYD outgrows anomaly's `SettingsShell` (e.g. wants a draggable split between strategy list and details, or a tab strip for multiple windows). `WindowTitlebar` is interesting for the borderless window's custom titlebar (drag regions).
- **Feasibility: MEDIUM** (flag + learning curve; prefer §6.1 first).

### 8.8 `surface` / `motion` — the visual grammar helpers

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/surface.rs`, `motion.rs`
- **`SurfaceLevel::{Panel, Card, Floating, Overlay}`** + `surface::apply(el, p, level, radius)` — one overhead light for every raised surface (top-lit 0.5 pt rim `surface::RIM`, height-scaled drops, glass fills `GLASS_FLOATING/GLASS_OVERLAY`). `surface::control_field(el, p, radius, active)` for form fields; `surface::control_rim/control_fill/control_contact` for controls; `surface::mini_caps(p, key, &["Ctrl","K"], h)` — miniature keycap chips for menu rows.
- **`motion`** — the one motion grammar: `SETTLE`, `SWIFT`, `DISCLOSURE`, `FOLD`, `POP_PRESS`, `REDUCED` springs; `motion::tactile_press(el, p)` for press feedback; `motion::modal_panel/modal_scrim/popover/menu` transitions; `anchor_for` origin-aware popover scaling.
- **Zapret fit:** any custom El ZYD draws (status bar, tray popup, titlebar pill) should use `surface::apply` + `motion::*` so it sits in the same lit scene. `Paint::surface(el)` is the one-liner for cards.
- **Feasibility: TRIVIAL** (helpers on existing dep).

### 8.9 `wizard` — `StepIndicator` / `DropZone`

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/wizard.rs`
- **API:** `StepIndicator::new(key, current, total).label("Choose a file").build(p)` — "Step 2 of 4" tabular caption over a segmented bar (a11y progressbar); `DropZone::new(key, title).subtitle(c).icon(g).hovering(b).disabled(b).build(p)` — lifted capsule that lights its rim in accent on drag-over. Designed to drop into a `ModalPanel` body.
- **Zapret fit:** onboarding wizard (install service → pick strategy → done); DropZone for importing `.dat`/`.bat` strategy files.
- **Feasibility: LOW** (DropZone needs drag-over state wiring from the window's drag events).

### 8.10 `Menu`/`ActionMenu` + `MenuItem` (row overflow menus)

- **Repo/path:** anomaly-rune-ui → `crates/anomaly-rune-ui/src/menu.rs` (+ `menu/state.rs`); rune-kit's `Menu/Menubar/context_menu` behind the `menu` feature (flag `menu = []`, empty).
- **API (anomaly, verified):** `MenuEntry::{Item(MenuItem), Separator}`; `MenuItem::new(id, label).icon(g).shortcut(&["Ctrl","D"]).danger(true).disabled(b).checked(b)`; `ActionMenu::new(key, &entries, &state, |s| &mut s.menu_state).label(l).placement(side, align).min_width(w).on_choose(|s, id, tx| …).trigger(button_el)` + `.mount(p, trigger_key, &mut layer)`; `MenuState::open_from_keyboard(&entries)`. Shortcuts render as miniature keycaps; danger items in danger ink.
- **Zapret fit:** strategy row `⋯` menus (Edit/Copy/Delete with ConfirmButton semantics), log-row context menu, tray icon menu (desktop-side).
- **Feasibility: LOW-MEDIUM.**

### 8.11 rune-theme-opencode icon catalogs

- **Repo/path:** rune → `themes/opencode/src/icons.rs` (60 KB: `SETTINGS_GEAR, APPEARANCE, SHIELD, INFO, EDIT, CIRCLE_EXCLAMATION, CIRCLE_CHECK, CIRCLE_X, STATUS, TERMINAL, SIDEBAR, LAYOUT_*, MAGNIFYING_GLASS, PLUS, FOLDER, …`), `app_icons.rs`, `file_icons.rs`, `tree_icons.rs`, `provider_icons.rs`; plus `rune_kit::glyphs` (CHECK, CLOSE, COPY, SEARCH, CHEVRON_*, CARET_RIGHT, INFO, WARNING, CIRCLE_CHECK, KEYBOARD, MIC, …) and `Kit::glyph` slots (close, caret_right…).
- **Zapret fit:** every hand-drawn/emoji glyph in `views.rs` (🔄 📦 ⏳ ❌) has a vector replacement here; `icon(&glyphs::CIRCLE_CHECK, 16.0)` + `p.tone_mark(tone)` is the idiom.
- **Feasibility: TRIVIAL** (static data).

### 8.12 OpenCode's `Keybind` display widget (rune-kit)

- **Repo/path:** rune → `crates/rune-kit-core/src/containers/keybind.rs` — `Keybind::new(&["Ctrl", "Shift", "Q"]).variant(KeybindVariant::{Neutral, Ghost}).keep_case().build(k)`; `.size(k) -> [w, h]`, `.aria_label()`, `aria-keyshortcuts` emission. Simpler than anomaly's 3D `keycaps` — good for dense tables (e.g. a shortcuts reference table).
- **Feasibility: TRIVIAL.**

---

## 9. Integration plan for ZYD (concrete deltas)

### 9.1 Cargo.toml

```toml
rune-kit = { git = "https://github.com/anomalyco/rune", rev = "fe9b5cfd5409a32d66958d3ecad4645197ae2c75",
             default-features = false,
             features = ["extra-widgets", "ansi-log"] }   # + "menu", "shell-layout", "table" as needed
# everything else already present; NO new crates required for §1-§8 (opencode-ui stays out)
```

All added features are empty flag lists in rune-kit-core (verified Cargo.toml lines 61-75) — no new transitive deps, no rustls/net-trust risk.

### 9.2 AppSpec / App wiring (src/main.rs)

```rust
let spec = AppSpec::<AppState> {
    fonts: rune_theme_opencode::FONTS,            // NEW: Inter + IBM Plex Mono actually render
    families: rune_theme_opencode::FAMILIES,      // NEW
    poll: Some(poll),                             // NEW: toasts.tick(now, tx); confirm_state.tick(now); update watch
    on_key: Some(on_key),                         // NEW: §3.1 dispatch
    ..AppSpec::new(APP_NAME, (900.0, 650.0), AppState::new, view)
};
let app = App::new(spec)
    .global_shortcut("ctrl+alt+z", toggle_window) // NEW (§3.5) — tray show/hide hotkey
    .window_options(WindowOptions::default().borderless(true));
```

### 9.3 View restructure (src/main.rs::view)

```rust
fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let p = Paint::from_cx(cx, s.dark, DensityProfile::Utility);   // s.dark: Option<bool>, §4
    let mut layer = Vec::new();
    let window = /* SettingsShell or existing layout, §6.1 */;
    mount_modals(s, p, &mut layer);        // §2.1
    mount_palette(s, p, &mut layer);       // §8.2
    ToastOverlay::new(&s.toasts, |s| &mut s.toasts).on_action(/*…*/).mount(p, cx, &mut layer);  // §1.1
    rune_kit::root(window, layer)          // ← overlays must mount through root()
}
```

### 9.4 AppState additions

`toasts: ToastHost`, `dark: Option<bool>`, `sidebar: SidebarState`, `shell: ShellStyle`, `palette: PaletteState`, `modal: Option<ModalKind>`, `remove_state: ConfirmState`, `update: UpdateStatus` + `update_watch: UpdateWatch`, `search: SettingsSearchState`, per-recorder `ShortcutRecorderState`s.

### 9.5 Known gaps / watch-items

- **Two-button toasts** (Restart Now + Later): anomaly `Toast` supports one action; use `ModalSheet` or single-action + close semantics for the second (§7.1).
- **`opencode-ui` remains off-limits** — anything from OpenCode desktop is pattern-only.
- **Global shortcuts on Windows**: API present under ZYD's features; smoke-test `App::global_shortcut` + `take_shortcut_errors` early (§3.5).
- **`extra-widgets` kit `ShortcutRecorder`** vs anomaly's: both exist; anomaly's matches the Anomaly keycap look — prefer it.
- **rune-update adoption** (§7.3) is optional but the `dialog.rs` helpers are a free instant win.

---

## Source index (all verified by reading files at the pinned revs)

**anomaly-rune-ui @ c173ff5** (`crates/anomaly-rune-ui/src/`): `lib.rs` (full export list), `toast.rs`, `modal.rs`, `theme.rs`, `status_pill.rs`, `segmented.rs`, `settings.rs`, `settings/shell.rs`, `settings/shell_style.rs`, `settings/sidebar.rs`, `settings/nav.rs`, `settings/controls.rs`, `settings_search.rs`, `about.rs`, `keycaps.rs`, `shortcut_recorder.rs`, `palette.rs`, `palette/state.rs`, `picker.rs`, `picker/state.rs`, `menu.rs`, `menu/state.rs`, `confirm_button.rs`, `decision.rs`, `copy.rs`, `callout.rs`, `empty_state.rs`, `wizard.rs`, `surface.rs`, `motion.rs`, `layout.rs`, `button.rs`, `permissions.rs`, `fact_row.rs`; reference app `apps/showcase/src/{main,chrome,state,actions,commands}.rs`, `apps/showcase/src/panes/modals.rs`; `README.md`.

**rune @ fe9b5cf**: `crates/rune/Cargo.toml` (feature graph: uber-shaders⇒full-runtime⇒dep:rune-shell), `crates/rune/src/lib.rs` (keymap re-exports), `crates/rune/src/flat_core/mod.rs` (AppSpec fields), `crates/rune/src/shortcuts/mod.rs`, `crates/rune/examples/shortcut_probe.rs`; `crates/rune-el/src/input/keymap.rs` (+ `keymap/*`), `crates/rune-el/src/input/chord.rs`, `crates/rune-el/src/el/tx/keymap.rs`, `crates/rune-el/src/el/handlers/keymap.rs`, `crates/rune-el/src/window/color_scheme.rs`, `crates/rune-el/src/runtime/cx.rs`, `crates/rune-el/src/shortcuts/parse.rs`, `crates/rune-el/src/el/modal.rs` (on_escape); `crates/rune-host/src/app/shortcuts.rs`, `crates/rune-host/src/app/handle.rs`; `crates/rune-shell/src/shortcuts/{mod,windows}.rs`; `crates/rune-headless/src/{dialog,shortcut,toast,lib}.rs`; `crates/rune-kit/src/lib.rs` (facade), `crates/rune-kit/Cargo.toml`, `crates/rune-kit-core/Cargo.toml` (features), `crates/rune-kit-core/src/lib.rs` (exports), `overlays/toast/{mod,stack}.rs`, `overlays/dialog/builder.rs`, `containers/keybind.rs`, `controls/segmented.rs`, `tokens/glyphs.rs`; `themes/opencode/src/{lib,icons}.rs`; `crates/rune-update/src/{lib,dialog}.rs`.

**opencode @ dev (39d1e459, 2026-12-27)** (`packages/desktop/`): `apps/desktop/src/surfaces/updater_progress.rs` (full), `apps/desktop/src/shell/chrome/status_toast.rs`, `apps/desktop/src/shell/input/{keymap,shortcuts}.rs`, `apps/desktop/src/workspace/windows/settings_sync.rs`, `crates/opencode-ui/src/toast/{mod,state,view,split}.rs`, `crates/opencode-ui/src/keymap/`, `features/settings/src/pages/about.rs`, `features/updater/src/`.

**Local checkouts used for verification:** `%USERPROFILE%\.cargo\git\checkouts\rune-c9b805e9ed8a3730\fe9b5cf`, `…\anomaly-rune-ui-4c2727b51705e6e9\c173ff5`, `…\opencode-34b03d2f4c8d6802\39d1e45` (the first two are the exact pinned revs ZYD builds against; the opencode checkout matches `dev` within hours of its tip).