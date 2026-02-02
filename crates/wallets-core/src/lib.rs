use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// View ↔ Protocol interface
// ---------------------------------------------------------------------------

/// The set of tools a View exposes to a Protocol.
/// Protocols build view content exclusively through these methods.
/// See docs/VIEW_SCHEMA.md for the full specification.
pub trait ViewToolkit {
    /// Replace the current document with a complete Document.
    /// This is the primary method — protocols build a Document and hand it to the View.
    fn set_document(&mut self, doc: Document);

    /// Convenience: display plain text as a single-paragraph document.
    fn display_text(&mut self, text: &str) {
        self.set_document(Document {
            title: String::new(),
            subtitle: None,
            byline: None,
            toc: Vec::new(),
            blocks: vec![Block::Paragraph(vec![Inline::Text(text.to_string())])],
            references: Vec::new(),
        });
    }
}

/// A protocol that drives a View through its toolkit.
/// The protocol receives a toolkit and calls its methods to build content.
pub trait Protocol {
    /// Build the view content using the provided toolkit.
    fn build(&self, toolkit: &mut dyn ViewToolkit);
}

// ---------------------------------------------------------------------------
// Document envelope
// ---------------------------------------------------------------------------

/// A structured document ready for rendering.
/// See docs/VIEW_SCHEMA.md § Document Envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Document {
    /// Document title. Rendered prominently by the View.
    pub title: String,
    /// Optional subtitle or deck.
    pub subtitle: Option<String>,
    /// Byline / author information.
    pub byline: Option<Byline>,
    /// Table-of-contents entries derived from headings.
    pub toc: Vec<TocEntry>,
    /// The body content as a sequence of blocks.
    pub blocks: Vec<Block>,
    /// References (footnotes, links) collected from the document.
    pub references: Vec<Reference>,
}

/// Author / attribution information.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Byline {
    /// Author name(s).
    pub authors: Vec<String>,
    /// Publication name or source.
    pub source: Option<String>,
    /// Publication date as free-form string.
    pub date: Option<String>,
}

/// A table-of-contents entry derived from a heading.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TocEntry {
    /// Heading level (1–6).
    pub level: u8,
    /// Heading text (plain text, no inline markup).
    pub text: String,
    /// Anchor id for scroll-to navigation.
    pub anchor: String,
}

/// A reference (footnote or link) collected from the document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reference {
    /// A short label or number (e.g. "1", "[a]").
    pub label: String,
    /// The URL or target.
    pub url: String,
    /// Optional display title.
    pub title: Option<String>,
}

// ---------------------------------------------------------------------------
// Block primitives — see docs/VIEW_SCHEMA.md § Block Primitives
// ---------------------------------------------------------------------------

/// A content block within a document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Block {
    /// A section heading. Generates a TOC entry.
    Heading {
        level: u8,
        text: Vec<Inline>,
        anchor: String,
    },
    /// A block of body text.
    Paragraph(Vec<Inline>),
    /// A standalone image without caption.
    Image {
        src: String,
        alt: String,
    },
    /// An image with a caption, presented as a self-contained unit.
    Figure {
        src: String,
        alt: String,
        caption: Vec<Inline>,
    },
    /// Structured tabular data. Not a layout mechanism.
    Table {
        caption: Option<Vec<Inline>>,
        headers: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    /// A numbered sequence of items.
    OrderedList {
        items: Vec<ListItem>,
        start: u32,
    },
    /// A bulleted sequence of items.
    UnorderedList(Vec<ListItem>),
    /// A block of preformatted code or data.
    CodeBlock {
        language: Option<String>,
        code: String,
    },
    /// A quotation or excerpt. Contains blocks.
    BlockQuote(Vec<Block>),
    /// A visual separator between sections.
    ThematicBreak,
}

/// A single item in a list.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListItem {
    /// The item's content blocks.
    pub content: Vec<Block>,
}

// ---------------------------------------------------------------------------
// Inline primitives — see docs/VIEW_SCHEMA.md § Inline Primitives
// ---------------------------------------------------------------------------

/// An inline content element within a block.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Inline {
    /// Plain text with no special semantics.
    Text(String),
    /// Semantically strong text (View decides treatment, typically bold).
    Strong(Vec<Inline>),
    /// Semantically emphasised text (View decides treatment, typically italic).
    Emphasis(Vec<Inline>),
    /// A navigable reference.
    Link { content: Vec<Inline>, url: String },
    /// Inline code span (View renders in monospace per UX Pack).
    Code(String),
    /// Superscript text (e.g. footnote references).
    Superscript(Vec<Inline>),
    /// Subscript text (e.g. chemical formulae).
    Subscript(Vec<Inline>),
}
