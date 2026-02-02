# Wallets Reader

A GPU-accelerated, AI-powered web reader with integrated peer-to-peer payments, hi-fi audio playback, and purchasable typographic systems. Not a web browser.

## Architecture

Four layers. Every piece of code belongs to exactly one.

- **View** — Rendering surface. Window, GPU, text layout, accessibility, audio output. Exposes tools to protocols via `ViewToolkit` trait.
- **Document** — Interchange format. `Block`, `Document`, `Byline`, etc. in `wallets-core`. The contract between View and Protocol.
- **Userland** — User's interface to the protocol layer. Status bar, URL entry, feedback to agents, View Source, View Transforms.
- **Protocol** — Anything that produces a Document by calling `ViewToolkit` methods. Identified by URI scheme (`https://`, `xno://`, `wns://`, `wallets://`).

## Crate structure

```
crates/
  reader/         — binary, the main application (View + Userland + protocol router)
  wallet-daemon/  — binary, separate process for wallet operations (Phase 2)
  wallets-core/   — library, shared types and traits (Document model, ViewToolkit, Protocol)
```

## Development plan

See `docs/DEVELOPMENT_PLAN.md` for the full deliverable list with IDs, layer assignments, and status tracking.

## Team

| Name | Role | Command | Domain |
|------|------|---------|--------|
| **Marcus Chen** | Developer | `/dev` | View, GPU, rendering, Rust architecture, Mac App Store |
| **Priya Sharma** | QA | `/qa` | Failure modes, security, memory safety, fuzzing |
| **Tomás Álvarez** | Test | `/test` | Test coverage, determinism, CI, benchmarking |
| **Sarah Okonkwo** | UX / Accessibility | `/ux` | AccessKit, WCAG AAA, keyboard nav, VoiceOver |
| **Elena Vasquez** | AI / Data | `/ai` | ETL pipelines, transforms, ML models, data quality |
| **Kai Nakamura** | Crypto | `/crypto` | Wallet, Nano, Ethereum, WNS, cryptographic ops |
| **James Whitfield** | Product Manager | `/pm` | Scope, sequencing, resourcing, ship readiness |

## Coordination

- `/sprint` — James facilitates sprint planning. Proposes deliverables, assignments, and definitions of done.
- `/review` — Full team review from all seven perspectives.
- Sprints are proposed by James and agreed with the project owner before work begins.
- The PM owns resourcing. The team works together — no one works in isolation.
- Cross-cutting gates: View work needs Sarah's accessibility review. Wallet code needs Kai + Priya security review. Every deliverable gets tests from Tomás.

## Code conventions

- Rust stable, edition 2021
- `thiserror` for library errors, `anyhow` for binary top-level
- Public API is minimal: default to `pub(crate)`
- No `.unwrap()` on external input
- No `TODO` without a deliverable ID (e.g. `// TODO(0.12): keyboard navigation`)
- `cargo clippy --workspace` and `cargo test --workspace` must pass
