use scraper::{ElementRef, Html, Selector};
use wallets_core::{
    Block, Byline, Document, Inline, ListItem, Protocol, Reference, TocEntry, ViewToolkit,
};

/// The HTTPS protocol. Fetches a web page, parses HTML, and extracts
/// content into a Document using the View Schema primitives.
pub(crate) struct WebProtocol {
    document: Document,
}

impl WebProtocol {
    /// Fetch a URL and extract its content into a Document.
    pub(crate) async fn fetch(url: &str) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent("WalletsReader/0.1 (https://github.com/paulharwood/wallets-app)")
            .build()?;

        let response = client.get(url).send().await?;

        let status = response.status();
        if !status.is_success() {
            anyhow::bail!("HTTP {status} for {url}");
        }

        let html = response.text().await?;
        let document = extract_wikipedia(&html, url);
        Ok(Self { document })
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

    let content_sel = Selector::parse(".mw-parser-output").unwrap();
    if let Some(content) = doc.select(&content_sel).next() {
        extract_content(content, url, &mut blocks, &mut toc, &mut references);
    }

    Document {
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
        "reference",
        "toc",
        "infobox",
        "metadata",
        "mbox-small",
        "vertical-navbox",
    ];

    if let Some(id) = el.attr("id") {
        if id == "toc" || id == "catlinks" || id.starts_with("mw-") {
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

            "figure" | "div" => {
                if let Some(figure) = try_extract_figure(&el, base) {
                    blocks.push(figure);
                }
            }

            "hr" => {
                blocks.push(Block::ThematicBreak);
            }

            _ => {}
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
