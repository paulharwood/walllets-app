# Wallets Reader — Development Plan

> Version 0.2 — 3 February 2026

## Architecture Layers

The system is built from four architectural layers. Every deliverable belongs to exactly one.

| Layer | Responsibility |
|-------|---------------|
| **View** | Rendering surface. Owns the window, native text layout, accessibility, audio output. Uses platform-native text views (NSTextView on macOS) for correct accessibility and typography. Exposes tools to protocols. Does not know where content comes from. |
| **Document** | The interchange format. Structured types (`Block`, `Document`, `Byline`, etc.) and the traits (`ViewToolkit`, `Protocol`) that bind View and Protocol together. |
| **Userland** | The user's interface to the protocol layer. Status bar, URL entry, feedback to agents, View Source, View Transforms. |
| **Protocol** | Anything that produces a Document by calling ViewToolkit methods. Can be a script, an AI agent, a blockchain reader. Identified by URI scheme. |

## Protocols

| Protocol | Scheme | Description | Phase |
|----------|--------|-------------|-------|
| Hello | `hello://` | Test protocol. Pushes static text to View. | 0 |
| Web | `https://` | HTTP fetching, DOM extraction, AI-driven ETL to Document. | 0–1 |
| Wallets | `wallets://` | Internal app surfaces: settings, store, address book, about. | 2–4 |
| WNS | `wns://` | Wallet Name System. Resolves human names to resources. | 2 |
| Nano | `xno://` | Nano block-lattice. Accounts, balances, transactions. | 2 |
| Ethereum | `eth://` | Ethereum blockchain. | Future |
| Hyper | `hyper://` | P2P content distribution. | Future |

---

## Phase 0 — Foundation: The Wikipedia Reader

Goal: fetch a Wikipedia page over HTTPS, extract it into a structured Document, and render it beautifully with full keyboard navigation and native accessibility. The View layer uses platform-native text rendering for correct typography and seamless VoiceOver integration.

| ID | Deliverable | Layer | Status |
|----|-------------|-------|--------|
| 0.1 | Cargo workspace and crate structure | — | Done |
| 0.2 | ViewToolkit + Protocol traits | Document | Done |
| 0.3 | Structured document model types (`Block`, `Document`, `Byline`, `TocEntry`, `Reference`) | Document | Done |
| 0.4 | HelloProtocol (`hello://`) | Protocol: Hello | Done |
| 0.5 | ~~GPU rendering surface (wgpu + winit)~~ | View | Superseded by 0.25 |
| 0.6 | ~~Basic text rendering (cosmic-text + glyphon)~~ | View | Superseded by 0.25 |
| 0.7 | ~~Document layout engine — map `Block` variants to positioned regions~~ | View | Superseded by 0.25 |
| 0.8 | HTTP fetching (reqwest + rustls) | Protocol: Web | Done |
| 0.9 | HTML parsing (html5ever) — DOM tree from raw HTML | Protocol: Web | Done |
| 0.10 | Wikipedia extraction — first ETL ruleset for the Web protocol | Protocol: Web | Done |
| 0.11 | Protocol router — dispatch by URI scheme | Protocol | Done |
| 0.12 | Keyboard navigation — scroll, section jump, focus management | View | Done |
| 0.13 | Dark / light / high-contrast colour modes | View | Done |
| 0.14 | Font scaling (14px–72px) with proportional layout reflow | View | Done |
| 0.15 | ~~AccessKit integration — Block to accessibility role mapping~~ | View | Superseded by 0.25 (native a11y) |
| 0.16 | Status line + URL bar | Userland | Done |
| 0.17 | Protocol status codes — universal status model for all protocols | Document + Protocol | Done |
| 0.18 | Move status bar to bottom of viewport | View | Done |
| 0.19 | ET Book embedded fonts + GPU rectangle renderer (underlines) | View | Done |
| 0.20 | Link hit-testing — per-link metadata, bounding rects, cursor hover | View | Done |
| 0.21 | Clickable links — Wikipedia in-app navigation, external to browser | View + Protocol | Done |
| 0.22 | DPI bug fix — ScaleFactorChanged defers to Resized for rebuild | View | Done |
| 0.23 | Phosphor Light icon font, external link icons, macOS titlebar removal + fade, code block separators | View | Done |
| 0.24 | Split status bar (URL left, info right), loading animation + progress bar, Cmd+L copy URL | Userland + View | Done |

### Phase 0b — Native View Migration

**Architectural pivot**: The wgpu + glyphon renderer (0.5–0.7) is deprecated in favour of native macOS text rendering via AppKit. This decision is driven by accessibility:

- **NSTextView provides VoiceOver support for free** — no AccessKit mapping required
- **Native text selection, copy, and services** — system-level integration
- **CoreText renders with proper font hinting** — matches every other Mac app
- **Native scroll physics and momentum** — users expect this behaviour
- **Reduced maintenance surface** — we render documents, not graphics engines

The GPU renderer served its purpose as a proof of concept. Production quality requires native platform integration. Cross-platform support (Phase 5) will use platform-native text views on each OS.

| ID | Deliverable | Layer | Status |
|----|-------------|-------|--------|
| 0.25 | Native macOS View — NSWindow + NSTextView + NSScrollView | View | In Progress |
| 0.26 | Port keyboard navigation — J/K scroll, H/L headings, Escape, Space/Shift+Space | View | Done |
| 0.27 | Port colour modes — light/dark/high-contrast via NSAppearance | View | Done |
| 0.28 | Port font scaling — Cmd+Plus/Minus with persistent preference | View | Done |
| 0.29 | Port status bar — bottom bar with URL, status, and loading indicator | Userland | Done |
| 0.30 | Port navigation — back/forward history, Cmd+[ and Cmd+] | Userland | Done |
| 0.31 | Port drawer — hamburger menu with Bookmarks/History/Settings tabs | Userland | Done |
| 0.32 | Retire wgpu renderer — remove `crates/reader`, rename `reader-native` to `reader` | — | Done |
| 0.33 | Link navigation — click Wikipedia links to navigate, external links to browser | View + Protocol | Done |
| 0.34 | External link icon — visual indicator for links that leave the app | View | Done |
| 0.35 | Remove title bar — borderless window with fade at top of text view | View | Done |
| 0.36 | Animated scroll — smooth scrolling with easing for keyboard navigation | View | Done |
| 0.37 | Drawer animation — view shrinks with rounded corners when drawer opens | View | Done |

### Phase 0c — Userland Architecture

**Architectural insight**: The Userland is the persistent control surface. Views are disposable document containers that live *on top of* the userland. The goal is minimal interface while reading — no clutter or distracting tools.

**Userland contains:**
- Control bar (status bar at bottom)
- Side panel with bookmarks, settings, and tab list of open views
- Can be shown/hidden while reading (keyboard toggle)
- Not a fixed UX — can be manipulated without distracting the reader

**Views:**
- Disposable document containers
- Can be created, destroyed, manipulated
- Designed for distraction-free reading
- User chooses whether to keep userland visible

| ID | Deliverable | Layer | Status |
|----|-------------|-------|--------|
| 0.40 | Userland module — refactor drawer to `userland.rs` with UserlandState | Userland | In Progress |
| 0.41 | View lifecycle — create, show, hide, destroy with proper memory cleanup | View | |
| 0.42 | Empty state — welcoming UI when no view is open | Userland | |
| 0.43 | Userland visibility toggle — single key hides/shows all userland chrome | Userland | |
| 0.44 | URL input — editable field to create new views | Userland | |
| 0.45 | View collection — store multiple views with unique IDs | View | |
| 0.46 | Tab list in side panel — show open views, click to switch | Userland | |
| 0.47 | View switching — hide current, show selected, preserve state | View | |
| 0.48 | Close view from tab list — X button removes view | Userland | |
| 0.49 | Keyboard view navigation — Cmd+1/2/3 or Ctrl+Tab to switch | Userland | |
| 0.50 | Session persistence — save open tabs on quit, restore on launch | Userland | |
| 0.51 | View thumbnails — mini previews in side panel | View + Userland | |
| 0.52 | Add view button — "+" in side panel to create new empty view | Userland | |
| 0.53 | Userland animation polish — smooth show/hide, panel slide | View | |
| 0.54 | Accessibility audit — full VoiceOver pass on new Userland | Userland | |

---

## Phase 1 — Intelligence + General Web

Goal: integrate local AI models for content extraction beyond Wikipedia. Add view modes, transparency tools, search, and history.

| ID | Deliverable | Layer | Status |
|----|-------------|-------|--------|
| 1.1 | Local AI agent pipeline (candle + GGUF models) | Protocol: Web | |
| 1.2 | Extractor agent (1–3B model, DOM to structured content) | Protocol: Web | |
| 1.3 | Structurer agent (rule-based + classifier) | Protocol: Web | |
| 1.4 | Summarizer agent (7–13B model, Full/Brief/Glance/Data modes) | Protocol: Web | |
| 1.5 | General web extraction — agent-driven ETL for arbitrary sites | Protocol: Web | |
| 1.6 | View modes (Full / Brief / Glance / Data) | View | |
| 1.7 | View Source — show raw DOM the protocol received | Userland | |
| 1.8 | View Transforms — show agent reasoning and ETL decisions | Userland | |
| 1.9 | User feedback to protocol — Userland to agent directive loop | Userland | |
| 1.10 | Learned ETL behaviours — per-source-pattern persistent transforms | Protocol: Web | |
| 1.11 | Search — Userland directs Web protocol to fetch results | Userland | |
| 1.12 | History | Protocol: Wallets | Done |
| 1.13 | Bookmarks | Protocol: Wallets | |

---

## Phase 2 — Wallet + Address Book + WNS

Goal: ship the wallet daemon, Nano payments, address book with local names, and WNS name resolution. The reader becomes a transactional client.

| ID | Deliverable | Layer | Status |
|----|-------------|-------|--------|
| 2.1 | Wallet daemon — separate process, Unix socket IPC | Protocol: Nano | |
| 2.2 | Seed generation + Argon2id encryption + BIP-44 derivation | Protocol: Nano | |
| 2.3 | Nano send / receive / balance / history | Protocol: Nano | |
| 2.4 | `xno://` account view — render account as Document | Protocol: Nano | |
| 2.5 | Site attachments — per-site sub-accounts, auto-pay limits | Protocol: Nano | |
| 2.6 | Payment types in document model (`PaymentRequirement`, `WebAction`) | Document | |
| 2.7 | Payment UI — confirm/reject from Userland | Userland | |
| 2.8 | Transaction history view | Protocol: Nano | |
| 2.9 | Address book + local names | Protocol: Wallets | |
| 2.10 | `wallets://contacts` view | Protocol: Wallets | |
| 2.11 | WNS name resolution | Protocol: WNS | |
| 2.12 | `wns://` resource lookup and display | Protocol: WNS | |

---

## Phase 3 — Audio

Goal: hi-fi audio playback integrated into the reading experience. FLAC, ALAC, DSD. Pay-per-track via Nano.

| ID | Deliverable | Layer | Status |
|----|-------------|-------|--------|
| 3.1 | Audio engine (symphonia + cpal) — decode and bit-perfect output | View | |
| 3.2 | Audio content types in document model (`AudioTrack`, `AudioFormat`) | Document | |
| 3.3 | Playback controls in Userland — play, pause, skip | Userland | |
| 3.4 | Audio payment integration — pay-per-track via site attachment | Protocol: Nano | |
| 3.5 | DSD support via DoP | View | |
| 3.6 | Bit-perfect output verification | View | |

---

## Phase 4 — UX Store

Goal: purchasable typographic systems. UX Packs contain fonts, rules, palettes, spacing. Sold for Nano, 100% to creators.

| ID | Deliverable | Layer | Status |
|----|-------------|-------|--------|
| 4.1 | UX Pack format specification and loader | View | |
| 4.2 | Default "Standard" pack (Literata + Inter + Commit Mono) | View | |
| 4.3 | UX Store marketplace at `wallets://store` | Protocol: Wallets | |
| 4.4 | Pack purchase flow (browse, pay, install) | Protocol: Nano + Userland | |
| 4.5 | Settings view at `wallets://settings` | Protocol: Wallets | |
| 4.6 | In-house premium packs | View | |
| 4.7 | Accessibility-focused pack | View | |

---

## Phase 5 — Polish + Multi-platform + Security

Goal: production hardening. Native text views per platform, accessibility audit, wallet security audit, i18n.

| ID | Deliverable | Layer | Status |
|----|-------------|-------|--------|
| 5.1 | Cross-platform builds — native text views per OS (NSTextView, GTK TextView, RichEdit) | View | |
| 5.2 | Accessibility audit — WCAG AAA verification (native a11y simplifies this) | View | |
| 5.3 | Security audit — wallet daemon hardening | Protocol: Nano | |
| 5.4 | i18n + RTL text + bidi layout | View + Document | |
| 5.5 | Bug bounty programme | — | |
| 5.6 | Performance profiling and optimisation | View | |

---

## Key

- **Status** is left blank until work begins. Use: `Done`, `In Progress`, or blank.
- **ID** format: `Phase.Item` — stable references for commits, PRs, and discussion.
- Each deliverable maps to exactly one **Layer** (except cross-cutting items tagged with both).
- Protocol deliverables are tagged with their specific protocol name and scheme.
