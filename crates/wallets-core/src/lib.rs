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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Byline {
    /// Author name(s).
    pub authors: Vec<String>,
    /// Publication name or source.
    pub source: Option<String>,
    /// Publication date as free-form string.
    pub date: Option<String>,
}

/// A table-of-contents entry derived from a heading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TocEntry {
    /// Heading level (1–6).
    pub level: u8,
    /// Heading text (plain text, no inline markup).
    pub text: String,
    /// Anchor id for scroll-to navigation.
    pub anchor: String,
}

/// A reference (footnote or link) collected from the document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListItem {
    /// The item's content blocks.
    pub content: Vec<Block>,
}

// ---------------------------------------------------------------------------
// Inline primitives — see docs/VIEW_SCHEMA.md § Inline Primitives
// ---------------------------------------------------------------------------

/// An inline content element within a block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal ViewToolkit implementation that captures the last document set.
    struct CaptureToolkit {
        doc: Option<Document>,
    }

    impl CaptureToolkit {
        fn new() -> Self {
            Self { doc: None }
        }
    }

    impl ViewToolkit for CaptureToolkit {
        fn set_document(&mut self, doc: Document) {
            self.doc = Some(doc);
        }
    }

    #[test]
    fn test_display_text_creates_single_paragraph_document() {
        let mut toolkit = CaptureToolkit::new();
        toolkit.display_text("Hello, deterministic world");

        let doc = toolkit.doc.expect("display_text should call set_document");
        assert!(doc.title.is_empty(), "title should be empty for display_text");
        assert_eq!(doc.blocks.len(), 1, "should have exactly one block");

        match &doc.blocks[0] {
            Block::Paragraph(inlines) => {
                assert_eq!(inlines.len(), 1, "paragraph should have one inline");
                match &inlines[0] {
                    Inline::Text(t) => assert_eq!(t, "Hello, deterministic world"),
                    other => panic!("expected Inline::Text, got {other:?}"),
                }
            }
            other => panic!("expected Block::Paragraph, got {other:?}"),
        }
    }

    #[test]
    fn test_document_serialization_roundtrip() {
        let doc = Document {
            title: "Roundtrip Test".to_string(),
            subtitle: Some("With subtitle".to_string()),
            byline: Some(Byline {
                authors: vec!["Alice".to_string(), "Bob".to_string()],
                source: Some("Test Suite".to_string()),
                date: Some("2025-01-01".to_string()),
            }),
            toc: vec![TocEntry {
                level: 2,
                text: "Section One".to_string(),
                anchor: "section-one".to_string(),
            }],
            blocks: vec![
                Block::Heading {
                    level: 2,
                    text: vec![Inline::Text("Section One".to_string())],
                    anchor: "section-one".to_string(),
                },
                Block::Paragraph(vec![
                    Inline::Text("Some text with ".to_string()),
                    Inline::Strong(vec![Inline::Text("bold".to_string())]),
                    Inline::Text(" and ".to_string()),
                    Inline::Link {
                        content: vec![Inline::Text("a link".to_string())],
                        url: "https://example.com".to_string(),
                    },
                ]),
                Block::UnorderedList(vec![
                    ListItem {
                        content: vec![Block::Paragraph(vec![Inline::Text(
                            "Item one".to_string(),
                        )])],
                    },
                    ListItem {
                        content: vec![Block::Paragraph(vec![Inline::Text(
                            "Item two".to_string(),
                        )])],
                    },
                ]),
                Block::CodeBlock {
                    language: Some("rust".to_string()),
                    code: "fn main() {}".to_string(),
                },
                Block::Image {
                    src: "https://example.com/img.png".to_string(),
                    alt: "An image".to_string(),
                },
                Block::Figure {
                    src: "https://example.com/fig.png".to_string(),
                    alt: "A figure".to_string(),
                    caption: vec![Inline::Text("Caption text".to_string())],
                },
                Block::ThematicBreak,
            ],
            references: vec![Reference {
                label: "1".to_string(),
                url: "https://example.com/ref".to_string(),
                title: Some("Reference title".to_string()),
            }],
        };

        let json = serde_json::to_string(&doc).expect("serialization should succeed");
        let deserialized: Document =
            serde_json::from_str(&json).expect("deserialization should succeed");

        assert_eq!(doc, deserialized, "roundtrip should produce identical document");
    }

    #[test]
    fn test_inline_nesting() {
        // Strong containing Link containing Text
        let nested = Inline::Strong(vec![Inline::Link {
            content: vec![Inline::Text("click here".to_string())],
            url: "https://example.com".to_string(),
        }]);

        // Verify the outer layer is Strong
        match &nested {
            Inline::Strong(children) => {
                assert_eq!(children.len(), 1, "Strong should contain one child");

                // Verify the middle layer is Link
                match &children[0] {
                    Inline::Link { content, url } => {
                        assert_eq!(url, "https://example.com");
                        assert_eq!(content.len(), 1, "Link should contain one child");

                        // Verify the inner layer is Text
                        match &content[0] {
                            Inline::Text(t) => assert_eq!(t, "click here"),
                            other => panic!("expected Inline::Text, got {other:?}"),
                        }
                    }
                    other => panic!("expected Inline::Link, got {other:?}"),
                }
            }
            other => panic!("expected Inline::Strong, got {other:?}"),
        }
    }
}
