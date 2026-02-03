use scraper::{ElementRef, Html, Selector};
use std::time::Duration;
use wallets_core::{
    Block, Byline, Document, Inline, ListItem, Protocol, ProtocolStatus, Reference, TocEntry,
    ViewToolkit,
};

/// The HTTPS protocol. Fetches a web page, parses HTML, and extracts
/// content into a Document using the View Schema primitives.
pub(crate) struct WebProtocol {
    document: Document,
}

impl WebProtocol {
    /// Fetch a URL and extract its content into a Document.
    /// Never returns an error — all failures are encoded as status-coded documents.
    pub(crate) async fn fetch(url: &str) -> Self {
        let client = match reqwest::Client::builder()
            .user_agent("Mozilla/5.0 (compatible; WalletsReader/0.1; +https://github.com/paulharwood/wallets-app)")
            .timeout(Duration::from_secs(30))
            .build()
        {
            Ok(c) => c,
            Err(e) => return Self { document: error_document(url, ProtocolStatus::protocol_error("https", vec![e.to_string()])) },
        };

        let response = match client.get(url).send().await {
            Ok(r) => r,
            Err(e) => {
                let status = if e.is_timeout() {
                    ProtocolStatus::timeout("https")
                } else {
                    ProtocolStatus::protocol_error("https", vec![e.to_string()])
                };
                return Self { document: error_document(url, status) };
            }
        };

        let http_status = response.status();
        if !http_status.is_success() {
            let status = match http_status.as_u16() {
                404 => ProtocolStatus::not_found("https"),
                403 => ProtocolStatus::forbidden("https"),
                401 => ProtocolStatus::unauthorized("https"),
                400..=499 => {
                    let mut s = ProtocolStatus::not_found("https");
                    s.message = format!("HTTP {http_status}");
                    s
                }
                500..=599 => ProtocolStatus::upstream_error("https", vec![format!("HTTP {http_status}")]),
                _ => ProtocolStatus::protocol_error("https", vec![format!("HTTP {http_status}")]),
            };
            return Self { document: error_document(url, status) };
        }

        let html = match response.text().await {
            Ok(h) => h,
            Err(e) => return Self { document: error_document(url, ProtocolStatus::protocol_error("https", vec![e.to_string()])) },
        };

        let document = extract_wikipedia(&html, url);
        Self { document }
    }
}

/// Build an error document for a given URL and status.
fn error_document(url: &str, status: ProtocolStatus) -> Document {
    let message = format!("{}: {}", status, url);
    let mut detail_blocks: Vec<Block> = vec![Block::Paragraph(vec![Inline::Text(message)])];
    for d in &status.detail {
        detail_blocks.push(Block::Paragraph(vec![Inline::Text(d.clone())]));
    }
    Document {
        status,
        title: String::new(),
        subtitle: None,
        byline: None,
        toc: Vec::new(),
        blocks: detail_blocks,
        references: Vec::new(),
    }
}

impl Protocol for WebProtocol {
    fn build(&self, toolkit: &mut dyn ViewToolkit) {
        toolkit.set_document(self.document.clone());
    }
}

// ---------------------------------------------------------------------------
// Wikipedia extraction (deliverable 0.10)
// ---------------------------------------------------------------------------

fn extract_wikipedia(html: &str, url: &str) -> Document {
    let doc = Html::parse_document(html);

    let title = extract_title(&doc);

    let byline = Some(Byline {
        authors: vec![],
        source: Some("Wikipedia, the free encyclopedia".to_string()),
        date: None,
    });

    let mut blocks = Vec::new();
    let mut toc = Vec::new();
    let mut references = Vec::new();

    // Use a specific selector to avoid picking up incidental .mw-parser-output
    // elements (e.g. inside "good article" star indicators). The main content
    // lives under #mw-content-text.
    let content_sel = Selector::parse("#mw-content-text .mw-parser-output").unwrap();
    let fallback_sel = Selector::parse(".mw-parser-output").unwrap();
    let primary = doc.select(&content_sel).next();
    let used_fallback = primary.is_none();
    let content_el = primary.or_else(|| doc.select(&fallback_sel).next());
    if let Some(content) = content_el {
        extract_content(content, url, &mut blocks, &mut toc, &mut references);
    }

    if blocks.is_empty() {
        blocks.push(Block::Paragraph(vec![Inline::Text(
            "Content could not be extracted from this page.".to_string(),
        )]));
        return Document {
            status: ProtocolStatus::extraction_failed("https", vec![format!("No content blocks extracted from {url}")]),
            title,
            subtitle: None,
            byline,
            toc,
            blocks,
            references,
        };
    }

    let status = if used_fallback {
        ProtocolStatus::partial("https", vec!["used fallback selector".to_string()])
    } else {
        ProtocolStatus::ok("https")
    };

    Document {
        status,
        title,
        subtitle: None,
        byline,
        toc,
        blocks,
        references,
    }
}

fn extract_title(doc: &Html) -> String {
    let sel = Selector::parse("#firstHeading").unwrap();
    if let Some(el) = doc.select(&sel).next() {
        return el.text().collect::<String>().trim().to_string();
    }

    let sel = Selector::parse("title").unwrap();
    if let Some(el) = doc.select(&sel).next() {
        let full: String = el.text().collect();
        // Wikipedia titles end with " - Wikipedia"
        return full
            .strip_suffix(" - Wikipedia")
            .unwrap_or(&full)
            .trim()
            .to_string();
    }

    String::from("Untitled")
}

/// CSS classes and IDs to skip during extraction.
fn should_skip_element(el: &scraper::node::Element) -> bool {
    let dominated_classes = [
        "mw-editsection",
        "navbox",
        "sidebar",
        "sistersitebox",
        "mw-empty-elt",
        "noprint",
        "mw-authority-control",
        "catlinks",
        "mw-references-wrap",
        "reflist",
        "refbegin",
        // "reference" removed - we want citation numbers [1], [2] to appear
        "toc",
        "infobox",
        "metadata",
        "mbox-small",
        "vertical-navbox",
    ];

    // Skip specific Wikipedia chrome IDs. Avoid broad id.starts_with("mw-")
    // which would accidentally skip content containers like #mw-content-text.
    let skip_ids = [
        "toc",
        "catlinks",
        "mw-navigation",
        "mw-panel",
        "mw-panel-toc",
        "mw-panel-toc-list",
        "mw-hidden-catlinks",
        "mw-normal-catlinks",
        "mw-content-subtitle",
        "mw-aria-live-region",
    ];
    if let Some(id) = el.attr("id") {
        if skip_ids.contains(&id) {
            return true;
        }
    }

    if let Some(class_attr) = el.attr("class") {
        for class in dominated_classes {
            if class_attr.contains(class) {
                return true;
            }
        }
    }

    matches!(el.name.local.as_ref(), "style" | "script" | "link" | "meta")
}

fn extract_content(
    content: ElementRef,
    base_url: &str,
    blocks: &mut Vec<Block>,
    toc: &mut Vec<TocEntry>,
    _references: &mut [Reference],
) {
    let base = base_url
        .find("://")
        .and_then(|i| base_url[i + 3..].find('/').map(|j| &base_url[..i + 3 + j]))
        .unwrap_or(base_url);

    for child in content.children() {
        let Some(el) = ElementRef::wrap(child) else {
            continue;
        };

        let tag = el.value().name.local.as_ref();

        if should_skip_element(el.value()) {
            continue;
        }

        match tag {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level: u8 = tag[1..].parse().unwrap_or(2);
                let text_content = extract_heading_text(&el);
                let anchor = el
                    .value()
                    .attr("id")
                    .map(String::from)
                    .unwrap_or_else(|| slug(&plain_text_from_inlines(&text_content)));

                if !plain_text_from_inlines(&text_content).trim().is_empty() {
                    toc.push(TocEntry {
                        level,
                        text: plain_text_from_inlines(&text_content),
                        anchor: anchor.clone(),
                    });
                    blocks.push(Block::Heading {
                        level,
                        text: text_content,
                        anchor,
                    });
                }
            }

            "p" => {
                let inlines = extract_inlines(&el, base);
                if !inlines.is_empty() && !is_whitespace_only(&inlines) {
                    blocks.push(Block::Paragraph(inlines));
                }
            }

            "ul" => {
                let items = extract_list_items(&el, base);
                if !items.is_empty() {
                    blocks.push(Block::UnorderedList(items));
                }
            }

            "ol" => {
                let items = extract_list_items(&el, base);
                let start: u32 = el
                    .value()
                    .attr("start")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(1);
                if !items.is_empty() {
                    blocks.push(Block::OrderedList { items, start });
                }
            }

            "blockquote" => {
                let mut inner_blocks = Vec::new();
                for inner_child in el.children() {
                    if let Some(inner_el) = ElementRef::wrap(inner_child) {
                        let inner_tag = inner_el.value().name.local.as_ref();
                        if inner_tag == "p" {
                            let inlines = extract_inlines(&inner_el, base);
                            if !inlines.is_empty() {
                                inner_blocks.push(Block::Paragraph(inlines));
                            }
                        }
                    }
                }
                if !inner_blocks.is_empty() {
                    blocks.push(Block::BlockQuote(inner_blocks));
                }
            }

            "pre" => {
                let code: String = el.text().collect();
                if !code.trim().is_empty() {
                    blocks.push(Block::CodeBlock {
                        language: None,
                        code,
                    });
                }
            }

            "figure" => {
                if let Some(figure) = try_extract_figure(&el, base) {
                    blocks.push(figure);
                }
            }

            "div" => {
                // Try to extract a figure (e.g. thumbnail wrapper), otherwise
                // descend into children. Modern Wikipedia wraps headings in
                // <div class="mw-heading"> which we must recurse through.
                if let Some(figure) = try_extract_figure(&el, base) {
                    blocks.push(figure);
                } else {
                    extract_content(el, base_url, blocks, toc, _references);
                }
            }

            "hr" => {
                blocks.push(Block::ThematicBreak);
            }

            // Structural containers — descend into children to find content
            // elements at any depth. This avoids brittleness when sites wrap
            // content in <section>, <article>, <main>, or nested <div>s.
            _ => {
                extract_content(el, base_url, blocks, toc, _references);
            }
        }
    }
}

fn extract_heading_text(el: &ElementRef) -> Vec<Inline> {
    // Wikipedia headings often have the text inside .mw-headline
    let headline_sel = Selector::parse(".mw-headline").unwrap();
    if let Some(headline) = el.select(&headline_sel).next() {
        return extract_inlines_from_children(&headline, "");
    }
    extract_inlines_from_children(el, "")
}

fn extract_inlines(el: &ElementRef, base: &str) -> Vec<Inline> {
    extract_inlines_from_children(el, base)
}

fn extract_inlines_from_children(el: &ElementRef, base: &str) -> Vec<Inline> {
    let mut inlines = Vec::new();

    for child in el.children() {
        match child.value() {
            scraper::Node::Text(text) => {
                let t = text.to_string();
                if !t.is_empty() {
                    inlines.push(Inline::Text(t));
                }
            }
            scraper::Node::Element(_) => {
                if let Some(child_el) = ElementRef::wrap(child) {
                    let tag = child_el.value().name.local.as_ref();

                    if should_skip_element(child_el.value()) {
                        continue;
                    }

                    match tag {
                        "b" | "strong" => {
                            let children = extract_inlines_from_children(&child_el, base);
                            if !children.is_empty() {
                                inlines.push(Inline::Strong(children));
                            }
                        }
                        "i" | "em" => {
                            let children = extract_inlines_from_children(&child_el, base);
                            if !children.is_empty() {
                                inlines.push(Inline::Emphasis(children));
                            }
                        }
                        "a" => {
                            let href = child_el.value().attr("href").unwrap_or("");
                            let url = resolve_url(href, base);
                            let children = extract_inlines_from_children(&child_el, base);
                            if !children.is_empty() {
                                inlines.push(Inline::Link {
                                    content: children,
                                    url,
                                });
                            }
                        }
                        "code" | "tt" => {
                            let t: String = child_el.text().collect();
                            if !t.is_empty() {
                                inlines.push(Inline::Code(t));
                            }
                        }
                        "sup" => {
                            let children = extract_inlines_from_children(&child_el, base);
                            if !children.is_empty() {
                                inlines.push(Inline::Superscript(children));
                            }
                        }
                        "sub" => {
                            let children = extract_inlines_from_children(&child_el, base);
                            if !children.is_empty() {
                                inlines.push(Inline::Subscript(children));
                            }
                        }
                        "br" => {
                            inlines.push(Inline::Text("\n".to_string()));
                        }
                        // For spans and other inline containers, descend into children
                        "span" | "small" | "abbr" | "cite" | "q" | "dfn" | "var" | "samp"
                        | "kbd" | "bdi" | "bdo" | "time" | "mark" | "ins" | "del" | "u" => {
                            inlines
                                .extend(extract_inlines_from_children(&child_el, base));
                        }
                        // Skip block-level elements that shouldn't appear inline
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    inlines
}

fn extract_list_items(el: &ElementRef, base: &str) -> Vec<ListItem> {
    let li_sel = Selector::parse(":scope > li").unwrap();
    let mut items = Vec::new();

    for li in el.select(&li_sel) {
        let inlines = extract_inlines(&li, base);
        if !inlines.is_empty() {
            items.push(ListItem {
                content: vec![Block::Paragraph(inlines)],
            });
        }
    }

    items
}

fn try_extract_figure(el: &ElementRef, base: &str) -> Option<Block> {
    let img_sel = Selector::parse("img").unwrap();
    let img = el.select(&img_sel).next()?;

    let src = img.value().attr("src").unwrap_or("");
    if src.is_empty() {
        return None;
    }

    let src = resolve_url(src, base);
    let alt = img
        .value()
        .attr("alt")
        .unwrap_or("Image")
        .to_string();

    let caption_sel = Selector::parse("figcaption, .thumbcaption").unwrap();
    if let Some(caption_el) = el.select(&caption_sel).next() {
        let caption = extract_inlines(&caption_el, base);
        if !caption.is_empty() {
            return Some(Block::Figure {
                src,
                alt,
                caption,
            });
        }
    }

    Some(Block::Image { src, alt })
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn resolve_url(href: &str, base: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        href.to_string()
    } else if href.starts_with("//") {
        format!("https:{href}")
    } else if href.starts_with('/') {
        format!("{base}{href}")
    } else {
        href.to_string()
    }
}

fn slug(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect()
}

fn plain_text_from_inlines(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        collect_plain_text(inline, &mut out);
    }
    out
}

fn collect_plain_text(inline: &Inline, out: &mut String) {
    match inline {
        Inline::Text(t) => out.push_str(t),
        Inline::Strong(children)
        | Inline::Emphasis(children)
        | Inline::Superscript(children)
        | Inline::Subscript(children) => {
            for child in children {
                collect_plain_text(child, out);
            }
        }
        Inline::Link { content, .. } => {
            for child in content {
                collect_plain_text(child, out);
            }
        }
        Inline::Code(t) => out.push_str(t),
    }
}

fn is_whitespace_only(inlines: &[Inline]) -> bool {
    let text = plain_text_from_inlines(inlines);
    text.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal Wikipedia-like HTML page used as a test fixture.
    /// Contains all the structural elements we need to exercise: title, headings,
    /// paragraphs, links, edit sections, lists, and figures.
    const FIXTURE_HTML: &str = r#"<!DOCTYPE html>
<html>
<head><title>Rust (programming language) - Wikipedia</title></head>
<body>
<h1 id="firstHeading">Rust (programming language)</h1>
<div class="mw-parser-output">
  <p>
    <b>Rust</b> is a general-purpose programming language emphasizing
    <a href="/wiki/Memory_safety">memory safety</a>.
  </p>
  <p>It was originally designed by <a href="https://example.com/graydon">Graydon Hoare</a>.</p>

  <h2 id="History"><span class="mw-headline" id="History">History</span><span class="mw-editsection">[<a href="/w/edit">edit</a>]</span></h2>

  <p>Development began in 2006.</p>

  <h3 id="Early_years"><span class="mw-headline" id="Early_years">Early years</span><span class="mw-editsection">[<a href="/w/edit">edit</a>]</span></h3>

  <p>The compiler was first written in OCaml.</p>

  <ul>
    <li>Feature one</li>
    <li>Feature two</li>
  </ul>

  <ol start="3">
    <li>Step three</li>
    <li>Step four</li>
  </ol>

  <figure>
    <img src="/images/rust-logo.png" alt="Rust logo" />
    <figcaption>The Rust programming language logo</figcaption>
  </figure>

  <div class="navbox">This should be skipped</div>
</div>
</body>
</html>"#;

    const FIXTURE_URL: &str = "https://en.wikipedia.org/wiki/Rust_(programming_language)";

    #[test]
    fn test_extract_title() {
        let doc = extract_wikipedia(FIXTURE_HTML, FIXTURE_URL);
        assert_eq!(
            doc.title, "Rust (programming language)",
            "should extract title from #firstHeading"
        );
    }

    #[test]
    fn test_extract_paragraphs() {
        let doc = extract_wikipedia(FIXTURE_HTML, FIXTURE_URL);

        let paragraph_count = doc
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::Paragraph(_)))
            .count();

        // The fixture has 4 paragraphs: intro with bold+link, Graydon sentence,
        // "Development began in 2006.", "The compiler was first written in OCaml."
        assert_eq!(
            paragraph_count, 4,
            "should extract 4 paragraph blocks from the fixture"
        );

        // Check the first paragraph contains "Rust" in a Strong inline
        if let Some(Block::Paragraph(inlines)) = doc.blocks.first() {
            let has_strong_rust = inlines.iter().any(|i| matches!(i, Inline::Strong(children) if {
                children.iter().any(|c| matches!(c, Inline::Text(t) if t.contains("Rust")))
            }));
            assert!(
                has_strong_rust,
                "first paragraph should contain Strong('Rust')"
            );
        } else {
            panic!("first block should be a Paragraph");
        }
    }

    #[test]
    fn test_extract_headings() {
        let doc = extract_wikipedia(FIXTURE_HTML, FIXTURE_URL);

        let headings: Vec<_> = doc
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Heading {
                    level,
                    text,
                    anchor,
                } => Some((level, text, anchor)),
                _ => None,
            })
            .collect();

        assert_eq!(headings.len(), 2, "should extract 2 heading blocks (h2 and h3)");

        // First heading: h2 "History"
        assert_eq!(*headings[0].0, 2, "first heading should be level 2");
        let h2_text = plain_text_from_inlines(headings[0].1);
        assert_eq!(h2_text, "History", "first heading text should be 'History'");

        // Second heading: h3 "Early years"
        assert_eq!(*headings[1].0, 3, "second heading should be level 3");
        let h3_text = plain_text_from_inlines(headings[1].1);
        assert_eq!(
            h3_text, "Early years",
            "second heading text should be 'Early years'"
        );

        // Verify TOC entries match
        assert_eq!(doc.toc.len(), 2, "TOC should have 2 entries");
        assert_eq!(doc.toc[0].level, 2);
        assert_eq!(doc.toc[0].text, "History");
        assert_eq!(doc.toc[1].level, 3);
        assert_eq!(doc.toc[1].text, "Early years");
    }

    #[test]
    fn test_extract_links() {
        let doc = extract_wikipedia(FIXTURE_HTML, FIXTURE_URL);

        // Collect all links from all paragraphs
        let mut links: Vec<(String, String)> = Vec::new();
        for block in &doc.blocks {
            if let Block::Paragraph(inlines) = block {
                collect_links(inlines, &mut links);
            }
        }

        // Should have at least 2 links: "memory safety" (relative) and "Graydon Hoare" (absolute)
        assert!(
            links.len() >= 2,
            "should extract at least 2 links, got {}",
            links.len()
        );

        // The relative link /wiki/Memory_safety should be resolved to the base URL
        let memory_safety = links
            .iter()
            .find(|(text, _)| text.contains("memory safety"));
        assert!(
            memory_safety.is_some(),
            "should find a 'memory safety' link"
        );
        let (_, url) = memory_safety.unwrap();
        assert_eq!(
            url, "https://en.wikipedia.org/wiki/Memory_safety",
            "relative URL should be resolved against the base"
        );

        // The absolute link should be preserved as-is
        let graydon = links.iter().find(|(text, _)| text.contains("Graydon"));
        assert!(graydon.is_some(), "should find a 'Graydon Hoare' link");
        let (_, url) = graydon.unwrap();
        assert_eq!(
            url, "https://example.com/graydon",
            "absolute URL should be preserved"
        );
    }

    /// Helper to collect (text, url) pairs from a tree of inlines.
    fn collect_links(inlines: &[Inline], out: &mut Vec<(String, String)>) {
        for inline in inlines {
            match inline {
                Inline::Link { content, url } => {
                    let text = plain_text_from_inlines(content);
                    out.push((text, url.clone()));
                    collect_links(content, out);
                }
                Inline::Strong(children)
                | Inline::Emphasis(children)
                | Inline::Superscript(children)
                | Inline::Subscript(children) => {
                    collect_links(children, out);
                }
                _ => {}
            }
        }
    }

    #[test]
    fn test_skip_edit_sections() {
        let doc = extract_wikipedia(FIXTURE_HTML, FIXTURE_URL);

        // The [edit] links inside .mw-editsection should NOT appear in heading text
        for block in &doc.blocks {
            if let Block::Heading { text, .. } = block {
                let heading_text = plain_text_from_inlines(text);
                assert!(
                    !heading_text.contains("edit"),
                    "heading '{}' should not contain edit section text",
                    heading_text
                );
            }
        }

        // Also verify no link pointing to /w/edit appears anywhere in blocks
        let mut all_links = Vec::new();
        for block in &doc.blocks {
            collect_block_links(block, &mut all_links);
        }
        let has_edit_link = all_links.iter().any(|url| url.contains("/w/edit"));
        assert!(
            !has_edit_link,
            "edit section links should be stripped from the document"
        );
    }

    /// Helper to collect all link URLs from a block tree.
    fn collect_block_links(block: &Block, out: &mut Vec<String>) {
        match block {
            Block::Paragraph(inlines) | Block::Heading { text: inlines, .. } => {
                collect_inline_urls(inlines, out);
            }
            Block::UnorderedList(items) | Block::OrderedList { items, .. } => {
                for item in items {
                    for b in &item.content {
                        collect_block_links(b, out);
                    }
                }
            }
            Block::BlockQuote(blocks) => {
                for b in blocks {
                    collect_block_links(b, out);
                }
            }
            Block::Figure { caption, .. } => {
                collect_inline_urls(caption, out);
            }
            _ => {}
        }
    }

    fn collect_inline_urls(inlines: &[Inline], out: &mut Vec<String>) {
        for inline in inlines {
            match inline {
                Inline::Link { content, url } => {
                    out.push(url.clone());
                    collect_inline_urls(content, out);
                }
                Inline::Strong(c)
                | Inline::Emphasis(c)
                | Inline::Superscript(c)
                | Inline::Subscript(c) => {
                    collect_inline_urls(c, out);
                }
                _ => {}
            }
        }
    }

    #[test]
    fn test_extract_lists() {
        let doc = extract_wikipedia(FIXTURE_HTML, FIXTURE_URL);

        // Find the unordered list
        let ul = doc
            .blocks
            .iter()
            .find(|b| matches!(b, Block::UnorderedList(_)));
        assert!(ul.is_some(), "should extract an unordered list");

        if let Some(Block::UnorderedList(items)) = ul {
            assert_eq!(items.len(), 2, "unordered list should have 2 items");

            // Check item content
            let first_text = item_plain_text(&items[0]);
            assert!(
                first_text.contains("Feature one"),
                "first item should contain 'Feature one', got '{first_text}'"
            );
            let second_text = item_plain_text(&items[1]);
            assert!(
                second_text.contains("Feature two"),
                "second item should contain 'Feature two', got '{second_text}'"
            );
        }

        // Find the ordered list
        let ol = doc
            .blocks
            .iter()
            .find(|b| matches!(b, Block::OrderedList { .. }));
        assert!(ol.is_some(), "should extract an ordered list");

        if let Some(Block::OrderedList { items, start }) = ol {
            assert_eq!(*start, 3, "ordered list should start at 3");
            assert_eq!(items.len(), 2, "ordered list should have 2 items");

            let first_text = item_plain_text(&items[0]);
            assert!(
                first_text.contains("Step three"),
                "first ordered item should contain 'Step three', got '{first_text}'"
            );
        }
    }

    /// Helper to extract plain text from a ListItem.
    fn item_plain_text(item: &ListItem) -> String {
        let mut out = String::new();
        for block in &item.content {
            if let Block::Paragraph(inlines) = block {
                out.push_str(&plain_text_from_inlines(inlines));
            }
        }
        out
    }

    /// Modern Wikipedia wraps headings in <div class="mw-heading"> containers
    /// and may include structural divs that are not figures. The extractor
    /// must recurse through these divs to find the actual content elements.
    const MODERN_WIKI_HTML: &str = r#"<!DOCTYPE html>
<html>
<head><title>Rust (programming language) - Wikipedia</title></head>
<body>
<h1 id="firstHeading">Rust (programming language)</h1>
<div class="mw-parser-output">
  <div class="shortdescription nomobile noexcerpt noprint searchaux" style="display:none">General-purpose programming language</div>
  <p class="mw-empty-elt"></p>
  <table class="infobox vevent"><tbody><tr><th>Rust</th></tr></tbody></table>
  <p><b>Rust</b> is a <a href="/wiki/General-purpose_programming_language">general-purpose</a> <a href="/wiki/Programming_language">programming language</a>.</p>
  <p>Rust supports multiple <a href="/wiki/Programming_paradigm">programming paradigms</a>.</p>
  <p>Software developer Graydon Hoare created Rust in 2006.</p>
  <meta property="mw:PageProp/toc" />
  <div class="mw-heading mw-heading2"><h2 id="History">History</h2><span class="mw-editsection"><span class="mw-editsection-bracket">[</span><a href="/w/edit"><span>edit</span></a><span class="mw-editsection-bracket">]</span></span></div>
  <div class="mw-heading mw-heading3"><h3 id="Early_years">2006–2009: Early years</h3><span class="mw-editsection"><span class="mw-editsection-bracket">[</span><a href="/w/edit"><span>edit</span></a><span class="mw-editsection-bracket">]</span></span></div>
  <figure class="mw-default-size mw-halign-right" typeof="mw:File/Thumb"><a href="/wiki/File:MozillaHQ.JPG"><img src="//upload.wikimedia.org/MozillaHQ.JPG" alt="Mozilla HQ" /></a><figcaption>Mozilla headquarters</figcaption></figure>
  <p>Rust began as a personal project by Mozilla employee Graydon Hoare in 2006.</p>
  <div class="mw-heading mw-heading3"><h3 id="Mozilla_sponsorship">2009–2012: Mozilla sponsorship</h3><span class="mw-editsection"><span class="mw-editsection-bracket">[</span><a href="/w/edit"><span>edit</span></a><span class="mw-editsection-bracket">]</span></span></div>
  <p>Mozilla officially sponsored the Rust project in 2009.</p>
  <div class="navbox">This should be skipped</div>
</div>
</body>
</html>"#;

    #[test]
    fn test_modern_wiki_paragraphs() {
        let doc = extract_wikipedia(MODERN_WIKI_HTML, FIXTURE_URL);

        let paragraphs: Vec<String> = doc
            .blocks
            .iter()
            .filter_map(|b| {
                if let Block::Paragraph(inlines) = b {
                    Some(plain_text_from_inlines(inlines))
                } else {
                    None
                }
            })
            .collect();

        // Should extract all 5 content paragraphs
        assert!(
            paragraphs.len() >= 5,
            "should extract at least 5 paragraphs from modern wiki HTML, got {}: {:?}",
            paragraphs.len(),
            paragraphs
        );
        assert!(
            paragraphs[0].contains("general-purpose"),
            "first paragraph should contain 'general-purpose'"
        );
        assert!(
            paragraphs.iter().any(|p| p.contains("Graydon Hoare")),
            "should have a paragraph mentioning Graydon Hoare"
        );
        assert!(
            paragraphs.iter().any(|p| p.contains("Mozilla officially")),
            "should have a paragraph about Mozilla sponsorship"
        );
    }

    #[test]
    fn test_modern_wiki_headings_in_divs() {
        let doc = extract_wikipedia(MODERN_WIKI_HTML, FIXTURE_URL);

        let headings: Vec<(u8, String)> = doc
            .blocks
            .iter()
            .filter_map(|b| {
                if let Block::Heading { level, text, .. } = b {
                    Some((*level, plain_text_from_inlines(text)))
                } else {
                    None
                }
            })
            .collect();

        // Should extract 3 headings: History (h2), Early years (h3), Mozilla sponsorship (h3)
        assert_eq!(
            headings.len(),
            3,
            "should extract 3 headings from div-wrapped headings, got {}: {:?}",
            headings.len(),
            headings
        );

        assert_eq!(headings[0].0, 2, "first heading should be h2");
        assert_eq!(headings[0].1, "History");

        assert_eq!(headings[1].0, 3, "second heading should be h3");
        assert!(headings[1].1.contains("Early years"));

        assert_eq!(headings[2].0, 3, "third heading should be h3");
        assert!(headings[2].1.contains("Mozilla sponsorship"));
    }

    #[test]
    fn test_modern_wiki_toc() {
        let doc = extract_wikipedia(MODERN_WIKI_HTML, FIXTURE_URL);

        assert_eq!(
            doc.toc.len(),
            3,
            "TOC should have 3 entries from div-wrapped headings"
        );
        assert_eq!(doc.toc[0].text, "History");
        assert_eq!(doc.toc[0].level, 2);
    }

    #[test]
    fn test_modern_wiki_figure() {
        let doc = extract_wikipedia(MODERN_WIKI_HTML, FIXTURE_URL);

        let has_figure = doc
            .blocks
            .iter()
            .any(|b| matches!(b, Block::Figure { .. }));
        assert!(has_figure, "should extract the figure from modern wiki HTML");
    }

    /// Real Wikipedia pages have multiple .mw-parser-output elements.
    /// The first is inside a "Good Article" star indicator (empty); the
    /// real content lives under #mw-content-text. The extractor must
    /// pick the right one.
    const MULTI_PARSER_OUTPUT_HTML: &str = r#"<!DOCTYPE html>
<html>
<head><title>Rust (programming language) - Wikipedia</title></head>
<body>
<h1 id="firstHeading">Rust (programming language)</h1>
<div id="mw-indicator-good-star" class="mw-indicator">
  <div class="mw-parser-output"><span></span></div>
</div>
<div id="mw-content-text" class="mw-body-content">
  <div class="mw-content-ltr mw-parser-output" lang="en" dir="ltr">
    <p><b>Rust</b> is a general-purpose programming language.</p>
    <p>It emphasizes memory safety.</p>
  </div>
</div>
</body>
</html>"#;

    #[test]
    fn test_multiple_mw_parser_output() {
        let doc = extract_wikipedia(MULTI_PARSER_OUTPUT_HTML, FIXTURE_URL);

        let paragraphs: Vec<String> = doc
            .blocks
            .iter()
            .filter_map(|b| {
                if let Block::Paragraph(inlines) = b {
                    Some(plain_text_from_inlines(inlines))
                } else {
                    None
                }
            })
            .collect();

        assert_eq!(
            paragraphs.len(),
            2,
            "should extract 2 paragraphs from the correct .mw-parser-output, got {}: {:?}",
            paragraphs.len(),
            paragraphs
        );
        assert!(
            paragraphs[0].contains("general-purpose"),
            "first paragraph should come from #mw-content-text container"
        );
    }

    #[test]
    fn test_fallback_selector_without_mw_content_text() {
        // No #mw-content-text wrapper — fallback to bare .mw-parser-output
        let html = r#"<!DOCTYPE html>
<html>
<head><title>Test - Wikipedia</title></head>
<body>
<h1 id="firstHeading">Test</h1>
<div class="mw-parser-output">
  <p>Fallback content works.</p>
</div>
</body>
</html>"#;

        let doc = extract_wikipedia(html, FIXTURE_URL);
        let paragraphs: Vec<_> = doc
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::Paragraph(_)))
            .collect();

        assert_eq!(
            paragraphs.len(),
            1,
            "fallback selector should find content without #mw-content-text"
        );
    }

    #[test]
    fn test_no_content_container() {
        let html = r#"<!DOCTYPE html>
<html>
<head><title>Empty - Wikipedia</title></head>
<body>
<h1 id="firstHeading">Empty Page</h1>
<div class="some-other-class"><p>Not in parser output.</p></div>
</body>
</html>"#;

        let doc = extract_wikipedia(html, FIXTURE_URL);

        // Should not panic, should have 0 content blocks but include
        // an error message paragraph
        assert_eq!(doc.title, "Empty Page");
        assert!(
            !doc.blocks.is_empty(),
            "should include an error paragraph when no content is found"
        );
        let text = plain_text_from_inlines(match &doc.blocks[0] {
            Block::Paragraph(inlines) => inlines,
            other => panic!("expected error Paragraph, got {other:?}"),
        });
        assert!(
            text.contains("could not be extracted"),
            "error paragraph should explain extraction failure, got: {text:?}"
        );
    }

    #[test]
    fn test_extract_figure() {
        let doc = extract_wikipedia(FIXTURE_HTML, FIXTURE_URL);

        let figure = doc
            .blocks
            .iter()
            .find(|b| matches!(b, Block::Figure { .. }));
        assert!(figure.is_some(), "should extract a Figure block");

        if let Some(Block::Figure { src, alt, caption }) = figure {
            assert_eq!(
                src, "https://en.wikipedia.org/images/rust-logo.png",
                "figure src should be resolved against base URL"
            );
            assert_eq!(alt, "Rust logo", "figure alt text should be 'Rust logo'");

            let caption_text = plain_text_from_inlines(caption);
            assert!(
                caption_text.contains("Rust programming language logo"),
                "caption should contain 'Rust programming language logo', got '{caption_text}'"
            );
        }
    }

    // Status code tests (0.17)

    #[test]
    fn test_status_ok_on_successful_extraction() {
        let doc = extract_wikipedia(FIXTURE_HTML, FIXTURE_URL);
        // FIXTURE_HTML uses bare .mw-parser-output (no #mw-content-text wrapper),
        // so it hits the fallback selector → Partial status.
        assert_eq!(doc.status.scheme, "https");
        assert_eq!(doc.status.code, 2100, "bare .mw-parser-output should produce Partial status");
    }

    #[test]
    fn test_status_ok_on_primary_selector() {
        let doc = extract_wikipedia(MULTI_PARSER_OUTPUT_HTML, FIXTURE_URL);
        assert_eq!(doc.status.code, 2000, "primary selector hit should produce OK");
        assert_eq!(doc.status.message, "OK");
    }

    #[test]
    fn test_status_extraction_failed_no_content() {
        let html = r#"<!DOCTYPE html>
<html>
<head><title>Empty - Wikipedia</title></head>
<body>
<h1 id="firstHeading">Empty Page</h1>
<div class="some-other-class"><p>Not in parser output.</p></div>
</body>
</html>"#;

        let doc = extract_wikipedia(html, FIXTURE_URL);
        assert_eq!(doc.status.code, 2503, "no content should produce Extraction Failed");
        assert_eq!(doc.status.scheme, "https");
    }

    #[test]
    fn test_status_partial_on_fallback() {
        // No #mw-content-text wrapper — fallback selector used
        let html = r#"<!DOCTYPE html>
<html>
<head><title>Test - Wikipedia</title></head>
<body>
<h1 id="firstHeading">Test</h1>
<div class="mw-parser-output">
  <p>Fallback content.</p>
</div>
</body>
</html>"#;

        let doc = extract_wikipedia(html, FIXTURE_URL);
        assert_eq!(doc.status.code, 2100, "fallback selector should produce Partial status");
        assert!(doc.status.detail.iter().any(|d| d.contains("fallback")));
    }

    #[test]
    fn test_error_document_structure() {
        let status = ProtocolStatus::not_found("https");
        let doc = error_document("https://example.com/nope", status);
        assert_eq!(doc.status.code, 2400);
        assert!(!doc.blocks.is_empty());
        let text = plain_text_from_inlines(match &doc.blocks[0] {
            Block::Paragraph(inlines) => inlines,
            other => panic!("expected Paragraph, got {other:?}"),
        });
        assert!(text.contains("Not Found"));
        assert!(text.contains("example.com"));
    }
}
