use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// View ↔ Protocol interface
// ---------------------------------------------------------------------------

/// The set of tools a View exposes to a Protocol.
/// Protocols build view content exclusively through these methods.
pub trait ViewToolkit {
    /// Display text content in the view.
    fn display_text(&mut self, text: &str);
}

/// A protocol that drives a View through its toolkit.
/// The protocol receives a toolkit and calls its methods to build content.
pub trait Protocol {
    /// Build the view content using the provided toolkit.
    fn build(&self, toolkit: &mut dyn ViewToolkit);
}

/// A structured document ready for rendering.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Document {
    /// Document title.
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
    /// Heading text.
    pub text: String,
    /// Anchor id for scroll-to navigation.
    pub anchor: String,
}

/// A content block within a document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Block {
    /// A heading with a level (1–6) and text.
    Heading { level: u8, text: String, anchor: String },
    /// A paragraph of text (may contain inline markup).
    Paragraph(String),
    /// A block quote.
    BlockQuote(Vec<Block>),
    /// An ordered list.
    OrderedList(Vec<ListItem>),
    /// An unordered list.
    UnorderedList(Vec<ListItem>),
    /// A code block with optional language tag.
    CodeBlock { language: Option<String>, code: String },
    /// A thematic break / horizontal rule.
    ThematicBreak,
    /// An image with src URL and optional alt text.
    Image { src: String, alt: Option<String> },
}

/// A single item in a list.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListItem {
    /// The item's content blocks.
    pub content: Vec<Block>,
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
