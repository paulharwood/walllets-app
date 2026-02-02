# View Schema

> Version 1.0 — Sprint 1

The View Schema defines the complete set of rendering primitives that a View exposes to protocols. A protocol can only produce Documents composed of these primitives. The View renders them according to the active UX Pack. This constraint is what makes Wallets Reader a reader, not a browser.

## Principles

1. **The schema is the product.** If a content type cannot be represented by these primitives, the protocol must simplify it — not the View.
2. **The View controls presentation.** Protocols supply structure and content. The View (via UX Pack) controls fonts, colours, spacing, and layout.
3. **No element has style.** There is no bold-red-16px. There is `Strong`. The View decides what strong looks like.
4. **Every primitive has an accessibility role.** If a primitive cannot be meaningfully announced by a screen reader, it does not belong in the schema.
5. **Fewer primitives is better.** Each new primitive must pass the gate: is this critical to reading?

---

## Block Primitives

Block primitives are the top-level content units of a Document. They stack vertically. The View controls spacing between them.

### Heading

A section heading. Generates a TOC entry and an accessibility landmark.

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `level` | `u8` (1–6) | Yes | Heading depth. 1 is the most prominent. |
| `text` | `Vec<Inline>` | Yes | Rich text content. |
| `anchor` | `String` | Yes | Unique ID for scroll-to navigation and TOC. |

**Accessibility role:** `Heading` with `level` property.

### Paragraph

A block of body text. The fundamental content unit.

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `content` | `Vec<Inline>` | Yes | Rich text content. |

**Accessibility role:** `Paragraph`.

### Image

A standalone image without caption. For diagrams, illustrations, or any visual content that stands alone.

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `src` | `String` | Yes | Image URL. |
| `alt` | `String` | Yes | Alt text. Required — no decorative images in a reader. |

**Accessibility role:** `Image` with alt text as accessible name.

### Figure

An image with a caption, presented as a self-contained unit. The View decides positioning (alongside text, full-width, etc.).

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `src` | `String` | Yes | Image URL. |
| `alt` | `String` | Yes | Alt text. Required — no decorative images in a reader. |
| `caption` | `Vec<Inline>` | Yes | Rich text caption displayed below the image. |

**Accessibility role:** `Figure` containing `Image` with alt text. Caption as `Description`.

### Table

Structured tabular data. Not a layout mechanism.

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `caption` | `Option<Vec<Inline>>` | No | Table caption/title. |
| `headers` | `Vec<Vec<Inline>>` | Yes | Column headers. May be empty for headerless tables. |
| `rows` | `Vec<Vec<Vec<Inline>>>` | Yes | Rows of cells, each cell is rich text. |

**Accessibility role:** `Table` with `ColumnHeader` cells and `Cell` cells. Caption as `Caption`.

**Constraint:** Tables are for data, not layout. The View renders them as a readable grid. On narrow viewports, the View may linearise tables into a list form.

### OrderedList

A numbered sequence of items.

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `items` | `Vec<ListItem>` | Yes | List items. |
| `start` | `u32` | No | Starting number. Defaults to 1. |

**Accessibility role:** `List` with `ListItem` children.

### UnorderedList

A bulleted sequence of items.

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `items` | `Vec<ListItem>` | Yes | List items. |

**Accessibility role:** `List` with `ListItem` children.

### ListItem

A single item in either list type. Contains blocks, allowing nested structure (a list item can contain paragraphs, nested lists, etc.).

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `content` | `Vec<Block>` | Yes | The item's content. |

### CodeBlock

A block of preformatted code or data.

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `language` | `Option<String>` | No | Language hint for syntax context (not highlighting — the UX Pack controls colours). |
| `code` | `String` | Yes | Raw code text. Whitespace is preserved. |

**Accessibility role:** `Code` region. Content is announced as preformatted text.

### BlockQuote

A quotation or excerpt. Contains blocks, allowing paragraphs, lists, etc. within the quote.

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `content` | `Vec<Block>` | Yes | The quoted content. |

**Accessibility role:** `BlockQuote`.

### ThematicBreak

A visual separator between sections. No data — the View renders it according to the UX Pack.

**Accessibility role:** `Separator`.

---

## Inline Primitives

Inline primitives compose the rich text content within blocks. They form a flat sequence (no nesting of inline within inline, except as noted).

### Text

A plain text span with no special semantics.

| Field | Type | Description |
|-------|------|-------------|
| `text` | `String` | The text content. |

### Strong

Semantically strong text. The View decides visual treatment (typically bold).

| Field | Type | Description |
|-------|------|-------------|
| `content` | `Vec<Inline>` | The emphasised content. May contain nested inlines. |

### Emphasis

Semantically emphasised text. The View decides visual treatment (typically italic).

| Field | Type | Description |
|-------|------|-------------|
| `content` | `Vec<Inline>` | The emphasised content. May contain nested inlines. |

### Link

A navigable reference.

| Field | Type | Description |
|-------|------|-------------|
| `content` | `Vec<Inline>` | The link text. May contain nested inlines. |
| `url` | `String` | The target URL. |

**Accessibility role:** `Link` with accessible name from content.

### Code

An inline code span. The View renders in monospace per UX Pack.

| Field | Type | Description |
|-------|------|-------------|
| `text` | `String` | The code text. |

### Superscript

Superscript text, typically for footnote references.

| Field | Type | Description |
|-------|------|-------------|
| `content` | `Vec<Inline>` | The superscripted content. |

### Subscript

Subscript text, for chemical formulae and similar.

| Field | Type | Description |
|-------|------|-------------|
| `content` | `Vec<Inline>` | The subscripted content. |

---

## Document Envelope

The Document wraps the block content with metadata.

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `title` | `String` | Yes | Document title. Rendered prominently by the View. |
| `subtitle` | `Option<String>` | No | Subtitle or deck. |
| `byline` | `Option<Byline>` | No | Author and source attribution. |
| `toc` | `Vec<TocEntry>` | Yes | Table of contents, derived from headings. |
| `blocks` | `Vec<Block>` | Yes | The body content. |
| `references` | `Vec<Reference>` | Yes | Footnotes and link references collected from the content. |

### Byline

| Field | Type | Description |
|-------|------|-------------|
| `authors` | `Vec<String>` | Author name(s). |
| `source` | `Option<String>` | Publication or source name. |
| `date` | `Option<String>` | Publication date as free-form string. |

### TocEntry

| Field | Type | Description |
|-------|------|-------------|
| `level` | `u8` | Heading level (1–6). |
| `text` | `String` | Plain text heading (no inline markup). |
| `anchor` | `String` | Matches the heading's anchor for scroll-to. |

### Reference

| Field | Type | Description |
|-------|------|-------------|
| `label` | `String` | Short label or number (e.g. "1", "[a]"). |
| `url` | `String` | Target URL. |
| `title` | `Option<String>` | Optional display title. |

---

## ViewToolkit Methods

The `ViewToolkit` trait is the programmatic interface to the View. Protocols call these methods to construct a Document within the View.

| Method | Description |
|--------|-------------|
| `set_document(doc: Document)` | Replace the current document with a complete Document. This is the primary method — protocols build a Document struct and hand it to the View. |
| `display_text(text: &str)` | Convenience: display plain text as a single-paragraph document. Used by simple protocols (e.g. HelloProtocol). |

The ViewToolkit is intentionally minimal. The Document struct is the interchange format. Protocols build Documents; the View renders them. The toolkit is not a drawing API — it is a document submission interface.

---

## What the View Will NOT Render

These are explicit exclusions. If a protocol encounters this content in its source, it must either transform it into a supported primitive or discard it.

| Excluded | Reason |
|----------|--------|
| Inline styles or CSS | The UX Pack controls all visual presentation. |
| Custom fonts per-element | Fonts are a UX Pack concern, not a content concern. |
| Custom colours per-element | Colours are a UX Pack concern. |
| Arbitrary layout (float, grid, flexbox) | The View controls layout. Content is a vertical sequence of blocks. |
| iframes or embedded documents | Security boundary. Not a browser. |
| Forms or interactive inputs | Not a browser. Read-only content. |
| Scripts or executable content | Not a browser. No JS, no WASM in documents. |
| Video | Out of scope (audio is supported in Phase 3). |
| Animations or transitions | Accessibility and simplicity. |
| Decorative images without alt text | Every image must have alt text. Decorative images are discarded by the protocol. |

---

## Accessibility Role Mapping

Every block and inline primitive maps to an accessibility role. The View must construct the AccessKit tree using these mappings. This is not optional — the accessibility tree is the document.

| Primitive | AccessKit Role | Properties |
|-----------|---------------|------------|
| Document (envelope) | `Document` | Title as accessible name |
| Heading | `Heading` | `level` property |
| Paragraph | `Paragraph` | — |
| Image | `Image` | Alt text as accessible name |
| Figure | `Figure` | Image alt as name, caption as description |
| Table | `Table` | Caption as name |
| Table header cell | `ColumnHeader` | — |
| Table body cell | `Cell` | Row/column index |
| OrderedList | `List` | — |
| UnorderedList | `List` | — |
| ListItem | `ListItem` | Position in set, set size |
| CodeBlock | `Code` | Preformatted |
| BlockQuote | `BlockQuote` | — |
| ThematicBreak | `Separator` | — |
| Link | `Link` | URL as value, content as name |
| Strong | `Strong` | — |
| Emphasis | `Emphasis` | — |
| Superscript | `Superscript` | — |
| Subscript | `Subscript` | — |

---

## Schema Version

This document defines **View Schema v1.0**. New primitives require a schema version bump, a team review, and passage through the UX Gate: *is this primitive critical to reading?*
