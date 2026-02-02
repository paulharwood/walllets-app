use std::sync::Arc;

use accesskit_winit::Adapter as A11yAdapter;
use wallets_core::{Block, Document, Inline, ViewToolkit};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

// ---------------------------------------------------------------------------
// ViewToolkit implementation — stores content from protocol calls
// ---------------------------------------------------------------------------

pub(crate) struct ViewContent {
    pub(crate) document: Option<Document>,
}

impl ViewContent {
    pub(crate) fn new() -> Self {
        Self { document: None }
    }
}

impl ViewToolkit for ViewContent {
    fn set_document(&mut self, doc: Document) {
        self.document = Some(doc);
    }
}

// ---------------------------------------------------------------------------
// Colour modes (0.13)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum ColourMode {
    Light,
    Dark,
    HighContrast,
}

impl ColourMode {
    fn next(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::HighContrast,
            Self::HighContrast => Self::Light,
        }
    }

    fn palette(self) -> ColourPalette {
        match self {
            Self::Light => ColourPalette {
                background: wgpu::Color {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
                foreground: glyphon::Color::rgb(26, 26, 26),
                heading: glyphon::Color::rgb(0, 0, 0),
                link: glyphon::Color::rgb(0, 102, 204),
                code: glyphon::Color::rgb(51, 51, 51),
                subdued: glyphon::Color::rgb(102, 102, 102),
                separator: glyphon::Color::rgb(153, 153, 153),
                focus: glyphon::Color::rgb(0, 102, 204),
            },
            Self::Dark => ColourPalette {
                background: wgpu::Color {
                    r: 0.102,
                    g: 0.102,
                    b: 0.102,
                    a: 1.0,
                },
                foreground: glyphon::Color::rgb(224, 224, 224),
                heading: glyphon::Color::rgb(255, 255, 255),
                link: glyphon::Color::rgb(108, 180, 238),
                code: glyphon::Color::rgb(204, 204, 204),
                subdued: glyphon::Color::rgb(153, 153, 153),
                separator: glyphon::Color::rgb(85, 85, 85),
                focus: glyphon::Color::rgb(108, 180, 238),
            },
            // WCAG AAA: 7:1 contrast ratio on all text against pure black.
            Self::HighContrast => ColourPalette {
                background: wgpu::Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 1.0,
                },
                foreground: glyphon::Color::rgb(255, 255, 255),
                heading: glyphon::Color::rgb(255, 255, 0),
                link: glyphon::Color::rgb(0, 255, 255),
                code: glyphon::Color::rgb(255, 255, 255),
                subdued: glyphon::Color::rgb(255, 255, 255),
                separator: glyphon::Color::rgb(255, 255, 255),
                focus: glyphon::Color::rgb(0, 255, 0),
            },
        }
    }
}

#[derive(Clone, Copy)]
struct ColourPalette {
    /// Window clear colour.
    background: wgpu::Color,
    /// Default body text colour.
    foreground: glyphon::Color,
    /// Heading text colour.
    heading: glyphon::Color,
    /// Link text colour (baked into rich text spans).
    link: glyphon::Color,
    /// Code and table text colour.
    code: glyphon::Color,
    /// Byline, captions, placeholders.
    subdued: glyphon::Color,
    /// Rules and separators.
    separator: glyphon::Color,
    /// Focused element highlight.
    focus: glyphon::Color,
}

// ---------------------------------------------------------------------------
// Document layout engine (0.7)
// ---------------------------------------------------------------------------

const MARGIN_LEFT: f32 = 50.0;
const MARGIN_TOP: f32 = 50.0;
const MARGIN_RIGHT: f32 = 50.0;
const BLOCK_SPACING: f32 = 16.0;
const HEADING_SPACE_ABOVE: f32 = 12.0;
const LIST_INDENT: f32 = 24.0;
const QUOTE_INDENT: f32 = 24.0;
const SCROLL_STEP: f32 = 40.0;
const SCROLL_PAGE_FACTOR: f32 = 0.85;
const STATUS_BAR_HEIGHT: f32 = 36.0;
const STATUS_BAR_PADDING: f32 = 9.0;
const SCALE_STEP: f32 = 0.1;
const SCALE_MIN: f32 = 0.75;
const SCALE_MAX: f32 = 4.0;
const SCALE_DEFAULT: f32 = 1.0;

struct LayoutBlock {
    buffer: glyphon::Buffer,
    x: f32,
    y: f32,
    height: f32,
    color: glyphon::Color,
}

struct DocumentLayout {
    blocks: Vec<LayoutBlock>,
    total_height: f32,
    /// Indices into `blocks` for heading LayoutBlocks, in document order.
    heading_indices: Vec<usize>,
}

impl DocumentLayout {
    fn new() -> Self {
        Self {
            blocks: Vec::new(),
            total_height: 0.0,
            heading_indices: Vec::new(),
        }
    }

    fn build(
        document: &Document,
        font_system: &mut glyphon::FontSystem,
        viewport_width: f32,
        palette: &ColourPalette,
        scale: f32,
    ) -> Self {
        let mut layout = Self::new();
        let content_width = viewport_width - MARGIN_LEFT - MARGIN_RIGHT;
        let mut y = MARGIN_TOP;

        // Title
        if !document.title.is_empty() {
            let buf = make_text_buffer(
                font_system,
                &document.title,
                scaled(32.0, 40.0, scale),
                content_width,
                glyphon::Attrs::new()
                    .family(glyphon::Family::Serif)
                    .weight(glyphon::Weight::BOLD),
            );
            let h = buffer_height(&buf);
            if h > 0.0 {
                layout.blocks.push(LayoutBlock {
                    buffer: buf,
                    x: MARGIN_LEFT,
                    y,
                    height: h,
                    color: palette.heading,
                });
                y += h + BLOCK_SPACING;
            }
        }

        // Subtitle
        if let Some(subtitle) = &document.subtitle {
            let buf = make_text_buffer(
                font_system,
                subtitle,
                scaled(20.0, 28.0, scale),
                content_width,
                glyphon::Attrs::new()
                    .family(glyphon::Family::Serif)
                    .style(glyphon::Style::Italic),
            );
            let h = buffer_height(&buf);
            if h > 0.0 {
                layout.blocks.push(LayoutBlock {
                    buffer: buf,
                    x: MARGIN_LEFT,
                    y,
                    height: h,
                    color: palette.subdued,
                });
                y += h + BLOCK_SPACING;
            }
        }

        // Byline
        if let Some(byline) = &document.byline {
            let mut text = String::new();
            if !byline.authors.is_empty() {
                text.push_str(&byline.authors.join(", "));
            }
            if let Some(source) = &byline.source {
                if !text.is_empty() {
                    text.push_str(" — ");
                }
                text.push_str(source);
            }
            if let Some(date) = &byline.date {
                if !text.is_empty() {
                    text.push_str(" · ");
                }
                text.push_str(date);
            }
            if !text.is_empty() {
                let buf = make_text_buffer(
                    font_system,
                    &text,
                    scaled(14.0, 20.0, scale),
                    content_width,
                    glyphon::Attrs::new()
                        .family(glyphon::Family::SansSerif)
                        .style(glyphon::Style::Italic),
                );
                let h = buffer_height(&buf);
                if h > 0.0 {
                    layout.blocks.push(LayoutBlock {
                        buffer: buf,
                        x: MARGIN_LEFT,
                        y,
                        height: h,
                        color: palette.subdued,
                    });
                    y += h + BLOCK_SPACING * 1.5;
                }
            }
        }

        // Body blocks
        for block in &document.blocks {
            y = layout.layout_block(font_system, block, content_width, y, 0.0, palette, scale);
        }

        layout.total_height = y + MARGIN_TOP;
        layout
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_block(
        &mut self,
        font_system: &mut glyphon::FontSystem,
        block: &Block,
        content_width: f32,
        mut y: f32,
        left_offset: f32,
        palette: &ColourPalette,
        scale: f32,
    ) -> f32 {
        let x = MARGIN_LEFT + left_offset;
        let available = (content_width - left_offset).max(100.0);

        match block {
            Block::Heading { text, level, .. } => {
                y += HEADING_SPACE_ABOVE;
                let metrics = match level {
                    1 => scaled(28.0, 36.0, scale),
                    2 => scaled(24.0, 32.0, scale),
                    3 => scaled(21.0, 28.0, scale),
                    _ => scaled(18.0, 26.0, scale),
                };
                let buf = make_inline_buffer(
                    font_system,
                    text,
                    metrics,
                    available,
                    glyphon::Attrs::new()
                        .family(glyphon::Family::Serif)
                        .weight(glyphon::Weight::BOLD),
                    palette.link,
                );
                let h = buffer_height(&buf);
                if h > 0.0 {
                    self.blocks.push(LayoutBlock {
                        buffer: buf,
                        x,
                        y,
                        height: h,
                        color: palette.heading,
                    });
                    self.heading_indices.push(self.blocks.len() - 1);
                    y += h;
                }
                y + BLOCK_SPACING
            }

            Block::Paragraph(inlines) => {
                let buf = make_inline_buffer(
                    font_system,
                    inlines,
                    scaled(18.0, 26.0, scale),
                    available,
                    glyphon::Attrs::new().family(glyphon::Family::Serif),
                    palette.link,
                );
                let h = buffer_height(&buf);
                if h > 0.0 {
                    self.blocks.push(LayoutBlock {
                        buffer: buf,
                        x,
                        y,
                        height: h,
                        color: palette.foreground,
                    });
                    y += h;
                }
                y + BLOCK_SPACING
            }

            Block::Image { alt, .. } => {
                // TODO(0.7): render actual images once image loading is implemented
                let placeholder = format!("[Image: {alt}]");
                let buf = make_text_buffer(
                    font_system,
                    &placeholder,
                    scaled(14.0, 20.0, scale),
                    available,
                    glyphon::Attrs::new()
                        .family(glyphon::Family::SansSerif)
                        .style(glyphon::Style::Italic),
                );
                let h = buffer_height(&buf);
                if h > 0.0 {
                    self.blocks.push(LayoutBlock {
                        buffer: buf,
                        x,
                        y,
                        height: h,
                        color: palette.subdued,
                    });
                    y += h;
                }
                y + BLOCK_SPACING
            }

            Block::Figure { alt, caption, .. } => {
                // Image placeholder
                let placeholder = format!("[Figure: {alt}]");
                let buf = make_text_buffer(
                    font_system,
                    &placeholder,
                    scaled(14.0, 20.0, scale),
                    available,
                    glyphon::Attrs::new()
                        .family(glyphon::Family::SansSerif)
                        .style(glyphon::Style::Italic),
                );
                let h = buffer_height(&buf);
                if h > 0.0 {
                    self.blocks.push(LayoutBlock {
                        buffer: buf,
                        x,
                        y,
                        height: h,
                        color: palette.subdued,
                    });
                    y += h + 4.0;
                }

                // Caption
                if !caption.is_empty() {
                    let buf = make_inline_buffer(
                        font_system,
                        caption,
                        scaled(14.0, 20.0, scale),
                        available,
                        glyphon::Attrs::new()
                            .family(glyphon::Family::SansSerif)
                            .style(glyphon::Style::Italic),
                        palette.link,
                    );
                    let h = buffer_height(&buf);
                    if h > 0.0 {
                        self.blocks.push(LayoutBlock {
                            buffer: buf,
                            x,
                            y,
                            height: h,
                            color: palette.subdued,
                        });
                        y += h;
                    }
                }
                y + BLOCK_SPACING
            }

            Block::UnorderedList(items) => {
                for item in items {
                    y = self.layout_list_item(
                        font_system,
                        item,
                        "\u{2022} ",
                        content_width,
                        y,
                        left_offset,
                        palette,
                        scale,
                    );
                }
                y + BLOCK_SPACING * 0.5
            }

            Block::OrderedList { items, start } => {
                for (i, item) in items.iter().enumerate() {
                    let prefix = format!("{}. ", start + i as u32);
                    y = self.layout_list_item(
                        font_system,
                        item,
                        &prefix,
                        content_width,
                        y,
                        left_offset,
                        palette,
                        scale,
                    );
                }
                y + BLOCK_SPACING * 0.5
            }

            Block::BlockQuote(blocks) => {
                // TODO(0.7): render vertical bar indicator on left edge
                for block in blocks {
                    y = self.layout_block(
                        font_system,
                        block,
                        content_width,
                        y,
                        left_offset + QUOTE_INDENT,
                        palette,
                        scale,
                    );
                }
                y
            }

            Block::CodeBlock { code, .. } => {
                let buf = make_text_buffer(
                    font_system,
                    code,
                    scaled(15.0, 21.0, scale),
                    available,
                    glyphon::Attrs::new().family(glyphon::Family::Monospace),
                );
                let h = buffer_height(&buf);
                if h > 0.0 {
                    self.blocks.push(LayoutBlock {
                        buffer: buf,
                        x,
                        y,
                        height: h,
                        color: palette.code,
                    });
                    y += h;
                }
                y + BLOCK_SPACING
            }

            Block::Table {
                caption,
                headers,
                rows,
            } => {
                // TODO(0.7): proper column-aligned table layout
                let mut text = String::new();
                if let Some(cap) = caption {
                    text.push_str(&collect_inlines_text(cap));
                    text.push('\n');
                }
                if !headers.is_empty() {
                    let cells: Vec<String> =
                        headers.iter().map(|h| collect_inlines_text(h)).collect();
                    text.push_str(&cells.join(" \u{2502} "));
                    text.push('\n');
                    text.push_str(&"\u{2500}".repeat(60));
                    text.push('\n');
                }
                for row in rows {
                    let cells: Vec<String> =
                        row.iter().map(|c| collect_inlines_text(c)).collect();
                    text.push_str(&cells.join(" \u{2502} "));
                    text.push('\n');
                }
                let buf = make_text_buffer(
                    font_system,
                    &text,
                    scaled(15.0, 21.0, scale),
                    available,
                    glyphon::Attrs::new().family(glyphon::Family::Monospace),
                );
                let h = buffer_height(&buf);
                if h > 0.0 {
                    self.blocks.push(LayoutBlock {
                        buffer: buf,
                        x,
                        y,
                        height: h,
                        color: palette.code,
                    });
                    y += h;
                }
                y + BLOCK_SPACING
            }

            Block::ThematicBreak => {
                let rule = "\u{2500}".repeat(40);
                let buf = make_text_buffer(
                    font_system,
                    &rule,
                    scaled(14.0, 20.0, scale),
                    available,
                    glyphon::Attrs::new().family(glyphon::Family::Monospace),
                );
                let h = buffer_height(&buf);
                if h > 0.0 {
                    self.blocks.push(LayoutBlock {
                        buffer: buf,
                        x,
                        y,
                        height: h,
                        color: palette.separator,
                    });
                    y += h;
                }
                y + BLOCK_SPACING
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_list_item(
        &mut self,
        font_system: &mut glyphon::FontSystem,
        item: &wallets_core::ListItem,
        prefix: &str,
        content_width: f32,
        mut y: f32,
        left_offset: f32,
        palette: &ColourPalette,
        scale: f32,
    ) -> f32 {
        let item_x = MARGIN_LEFT + left_offset + LIST_INDENT;
        let item_width = (content_width - left_offset - LIST_INDENT).max(100.0);

        let mut first = true;
        for block in &item.content {
            if first {
                first = false;
                if let Block::Paragraph(inlines) = block {
                    let mut prefixed = vec![Inline::Text(prefix.to_string())];
                    prefixed.extend(inlines.iter().cloned());
                    let buf = make_inline_buffer(
                        font_system,
                        &prefixed,
                        scaled(18.0, 26.0, scale),
                        item_width,
                        glyphon::Attrs::new().family(glyphon::Family::Serif),
                        palette.link,
                    );
                    let h = buffer_height(&buf);
                    if h > 0.0 {
                        self.blocks.push(LayoutBlock {
                            buffer: buf,
                            x: item_x,
                            y,
                            height: h,
                            color: palette.foreground,
                        });
                        y += h + 4.0;
                    }
                    continue;
                }
            }
            y = self.layout_block(
                font_system,
                block,
                content_width,
                y,
                left_offset + LIST_INDENT,
                palette,
                scale,
            );
        }
        y
    }
}

// ---------------------------------------------------------------------------
// Text buffer construction helpers
// ---------------------------------------------------------------------------

fn make_text_buffer(
    font_system: &mut glyphon::FontSystem,
    text: &str,
    metrics: glyphon::Metrics,
    width: f32,
    attrs: glyphon::Attrs,
) -> glyphon::Buffer {
    let mut buf = glyphon::Buffer::new(font_system, metrics);
    buf.set_size(font_system, Some(width), None);
    buf.set_text(font_system, text, attrs, glyphon::Shaping::Advanced);
    buf.shape_until_scroll(font_system, false);
    buf
}

fn make_inline_buffer(
    font_system: &mut glyphon::FontSystem,
    inlines: &[Inline],
    metrics: glyphon::Metrics,
    width: f32,
    base_attrs: glyphon::Attrs,
    link_color: glyphon::Color,
) -> glyphon::Buffer {
    let spans = inlines_to_rich_spans(inlines, base_attrs, link_color);
    let mut buf = glyphon::Buffer::new(font_system, metrics);
    buf.set_size(font_system, Some(width), None);
    if spans.is_empty() {
        buf.set_text(font_system, "", base_attrs, glyphon::Shaping::Advanced);
    } else {
        let refs: Vec<(&str, glyphon::Attrs)> =
            spans.iter().map(|(s, a)| (s.as_str(), *a)).collect();
        buf.set_rich_text(font_system, refs, base_attrs, glyphon::Shaping::Advanced);
    }
    buf.shape_until_scroll(font_system, false);
    buf
}

fn scaled(font_size: f32, line_height: f32, scale: f32) -> glyphon::Metrics {
    glyphon::Metrics::new(font_size * scale, line_height * scale)
}

fn buffer_height(buffer: &glyphon::Buffer) -> f32 {
    buffer
        .layout_runs()
        .last()
        .map(|run| run.line_top + run.line_height)
        .unwrap_or(0.0)
}

// ---------------------------------------------------------------------------
// Inline → rich text spans
// ---------------------------------------------------------------------------

fn inlines_to_rich_spans<'a>(
    inlines: &[Inline],
    base: glyphon::Attrs<'a>,
    link_color: glyphon::Color,
) -> Vec<(String, glyphon::Attrs<'a>)> {
    let mut spans = Vec::new();
    for inline in inlines {
        inline_to_span(inline, base, link_color, &mut spans);
    }
    spans
}

fn inline_to_span<'a>(
    inline: &Inline,
    attrs: glyphon::Attrs<'a>,
    link_color: glyphon::Color,
    spans: &mut Vec<(String, glyphon::Attrs<'a>)>,
) {
    match inline {
        Inline::Text(t) => {
            if !t.is_empty() {
                spans.push((t.clone(), attrs));
            }
        }
        Inline::Strong(children) => {
            let bold = attrs.weight(glyphon::Weight::BOLD);
            for child in children {
                inline_to_span(child, bold, link_color, spans);
            }
        }
        Inline::Emphasis(children) => {
            let italic = attrs.style(glyphon::Style::Italic);
            for child in children {
                inline_to_span(child, italic, link_color, spans);
            }
        }
        Inline::Link { content, .. } => {
            // TODO(0.12): make links interactive and navigable
            let link = attrs.color(link_color);
            for child in content {
                inline_to_span(child, link, link_color, spans);
            }
        }
        Inline::Code(t) => {
            if !t.is_empty() {
                let mono = attrs.family(glyphon::Family::Monospace);
                spans.push((t.clone(), mono));
            }
        }
        Inline::Superscript(children) | Inline::Subscript(children) => {
            // TODO(0.14): proper super/subscript vertical positioning
            for child in children {
                inline_to_span(child, attrs, link_color, spans);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Inline → plain text (for tables, list prefixes, etc.)
// ---------------------------------------------------------------------------

fn collect_inlines_text(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        collect_inline_text(inline, &mut out);
    }
    out
}

fn collect_inline_text(inline: &Inline, out: &mut String) {
    match inline {
        Inline::Text(t) => out.push_str(t),
        Inline::Strong(children)
        | Inline::Emphasis(children)
        | Inline::Superscript(children)
        | Inline::Subscript(children) => {
            for child in children {
                collect_inline_text(child, out);
            }
        }
        Inline::Link { content, .. } => {
            for child in content {
                collect_inline_text(child, out);
            }
        }
        Inline::Code(t) => out.push_str(t),
    }
}

// ---------------------------------------------------------------------------
// Accessibility tree (0.15) — Block to accessibility role mapping
// ---------------------------------------------------------------------------

const A11Y_ROOT: accesskit::NodeId = accesskit::NodeId(0);

/// Build a complete accessibility tree from a Document.
///
/// Node ID scheme: root = 0, then blocks assigned sequentially from 1.
/// Nested structures (list items, blockquote children) get their own IDs.
fn build_a11y_tree(doc: &Document, focus: accesskit::NodeId) -> accesskit::TreeUpdate {
    let mut nodes = Vec::new();
    let mut next_id = 1u64;
    let mut root_children = Vec::new();

    for block in &doc.blocks {
        let id = accesskit::NodeId(next_id);
        next_id += 1;
        root_children.push(id);
        a11y_block(block, id, &mut next_id, &mut nodes);
    }

    let mut root = accesskit::Node::new(accesskit::Role::Document);
    root.set_label(&*doc.title);
    root.set_children(root_children);
    root.add_action(accesskit::Action::ScrollDown);
    root.add_action(accesskit::Action::ScrollUp);
    nodes.insert(0, (A11Y_ROOT, root));

    accesskit::TreeUpdate {
        nodes,
        tree: Some(accesskit::Tree::new(A11Y_ROOT)),
        focus,
    }
}

/// Map a single Block to one or more accessibility nodes.
fn a11y_block(
    block: &Block,
    id: accesskit::NodeId,
    next_id: &mut u64,
    nodes: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
) {
    match block {
        Block::Heading { text, level, .. } => {
            let mut node = accesskit::Node::new(accesskit::Role::Heading);
            node.set_label(collect_inlines_text(text));
            node.set_level(*level as usize);
            node.add_action(accesskit::Action::Focus);
            node.add_action(accesskit::Action::ScrollIntoView);
            nodes.push((id, node));
        }
        Block::Paragraph(inlines) => {
            let mut node = accesskit::Node::new(accesskit::Role::Paragraph);
            node.set_value(collect_inlines_text(inlines));
            nodes.push((id, node));
        }
        Block::Image { alt, .. } => {
            let mut node = accesskit::Node::new(accesskit::Role::Image);
            node.set_label(alt.as_str());
            nodes.push((id, node));
        }
        Block::Figure { alt, caption, .. } => {
            let mut node = accesskit::Node::new(accesskit::Role::Figure);
            let label = if caption.is_empty() {
                alt.clone()
            } else {
                collect_inlines_text(caption)
            };
            node.set_label(label);
            nodes.push((id, node));
        }
        Block::UnorderedList(items) => {
            a11y_list(id, items, next_id, nodes);
        }
        Block::OrderedList { items, .. } => {
            a11y_list(id, items, next_id, nodes);
        }
        Block::BlockQuote(blocks) => {
            let mut node = accesskit::Node::new(accesskit::Role::Blockquote);
            let mut child_ids = Vec::new();
            for inner in blocks {
                let child_id = accesskit::NodeId(*next_id);
                *next_id += 1;
                child_ids.push(child_id);
                a11y_block(inner, child_id, next_id, nodes);
            }
            node.set_children(child_ids);
            nodes.push((id, node));
        }
        Block::CodeBlock { code, language } => {
            let mut node = accesskit::Node::new(accesskit::Role::Code);
            node.set_value(code.as_str());
            if let Some(lang) = language {
                node.set_label(format!("Code: {lang}"));
            }
            nodes.push((id, node));
        }
        Block::Table { caption, .. } => {
            let mut node = accesskit::Node::new(accesskit::Role::Table);
            if let Some(cap) = caption {
                node.set_label(collect_inlines_text(cap));
            }
            nodes.push((id, node));
        }
        Block::ThematicBreak => {
            let node = accesskit::Node::new(accesskit::Role::Splitter);
            nodes.push((id, node));
        }
    }
}

/// Build a List node with ListItem children.
fn a11y_list(
    id: accesskit::NodeId,
    items: &[wallets_core::ListItem],
    next_id: &mut u64,
    nodes: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
) {
    let mut node = accesskit::Node::new(accesskit::Role::List);
    let mut child_ids = Vec::new();
    for item in items {
        let item_id = accesskit::NodeId(*next_id);
        *next_id += 1;
        child_ids.push(item_id);
        let mut item_node = accesskit::Node::new(accesskit::Role::ListItem);
        let text: String = item
            .content
            .iter()
            .filter_map(|b| {
                if let Block::Paragraph(inlines) = b {
                    Some(collect_inlines_text(inlines))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        if !text.is_empty() {
            item_node.set_value(text);
        }
        nodes.push((item_id, item_node));
    }
    node.set_children(child_ids);
    nodes.push((id, node));
}

/// Walk document blocks to find the NodeId for the heading at a given
/// heading index (0-based among headings). Returns None if out of range.
fn a11y_heading_node_id(doc: &Document, heading_index: usize) -> Option<accesskit::NodeId> {
    let mut heading_count = 0usize;
    let mut next_id = 1u64;
    for block in &doc.blocks {
        let id = next_id;
        next_id += 1;
        if matches!(block, Block::Heading { .. }) {
            if heading_count == heading_index {
                return Some(accesskit::NodeId(id));
            }
            heading_count += 1;
        }
        // Skip child IDs for nested structures to keep in sync with build_a11y_tree
        a11y_skip_children(block, &mut next_id);
    }
    None
}

/// Advance next_id past any children of this block (for ID counting).
fn a11y_skip_children(block: &Block, next_id: &mut u64) {
    match block {
        Block::UnorderedList(items) | Block::OrderedList { items, .. } => {
            *next_id += items.len() as u64;
        }
        Block::BlockQuote(blocks) => {
            for inner in blocks {
                *next_id += 1;
                a11y_skip_children(inner, next_id);
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// GPU + text rendering state
// ---------------------------------------------------------------------------

struct RenderState {
    window: Arc<Window>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    font_system: glyphon::FontSystem,
    swash_cache: glyphon::SwashCache,
    text_atlas: glyphon::TextAtlas,
    text_renderer: glyphon::TextRenderer,
    viewport: glyphon::Viewport,
    layout: DocumentLayout,
    status_buffer: glyphon::Buffer,
}

// ---------------------------------------------------------------------------
// App — winit ApplicationHandler
// ---------------------------------------------------------------------------

pub(crate) struct App {
    content: ViewContent,
    uri: String,
    render: Option<RenderState>,
    a11y_adapter: Option<A11yAdapter>,
    a11y_proxy: Option<EventLoopProxy<accesskit_winit::Event>>,
    scroll_offset: f32,
    colour_mode: ColourMode,
    modifiers: ModifiersState,
    /// Index into `DocumentLayout::heading_indices` for the focused heading.
    focused_heading: Option<usize>,
    font_scale: f32,
}

impl App {
    pub(crate) fn new(content: ViewContent, uri: String) -> Self {
        Self {
            content,
            uri,
            render: None,
            a11y_adapter: None,
            a11y_proxy: None,
            scroll_offset: 0.0,
            colour_mode: ColourMode::Light,
            modifiers: ModifiersState::empty(),
            focused_heading: None,
            font_scale: SCALE_DEFAULT,
        }
    }

    pub(crate) fn run(self) -> anyhow::Result<()> {
        let event_loop =
            EventLoop::<accesskit_winit::Event>::with_user_event().build()?;
        event_loop.set_control_flow(ControlFlow::Wait);
        let mut app = self;
        app.a11y_proxy = Some(event_loop.create_proxy());
        event_loop.run_app(&mut app)?;
        Ok(())
    }

    fn clamp_scroll(&mut self) {
        let Some(render) = &self.render else { return };
        let viewport_h = render.config.height as f32 - STATUS_BAR_HEIGHT;
        let max = (render.layout.total_height - viewport_h).max(0.0);
        self.scroll_offset = self.scroll_offset.clamp(0.0, max);
    }

    fn status_text(&self) -> String {
        let mode = match self.colour_mode {
            ColourMode::Light => "Light",
            ColourMode::Dark => "Dark",
            ColourMode::HighContrast => "High Contrast",
        };
        let scale_pct = (self.font_scale * 100.0).round() as u32;
        format!("{} \u{00b7} {} \u{00b7} {}%", self.uri, mode, scale_pct)
    }

    fn rebuild_status_bar(&mut self) {
        let text = self.status_text();
        let Some(render) = &mut self.render else { return };
        let width = render.config.width as f32 - MARGIN_LEFT * 2.0;
        render.status_buffer.set_text(
            &mut render.font_system,
            &text,
            glyphon::Attrs::new().family(glyphon::Family::SansSerif),
            glyphon::Shaping::Advanced,
        );
        render
            .status_buffer
            .set_size(&mut render.font_system, Some(width), None);
        render
            .status_buffer
            .shape_until_scroll(&mut render.font_system, false);
    }

    fn rebuild_layout(&mut self) {
        let Some(render) = &mut self.render else { return };
        let palette = self.colour_mode.palette();
        render.layout = if let Some(doc) = &self.content.document {
            DocumentLayout::build(
                doc,
                &mut render.font_system,
                render.config.width as f32,
                &palette,
                self.font_scale,
            )
        } else {
            DocumentLayout::new()
        };
        self.focused_heading = None;
        self.rebuild_status_bar();
        self.update_a11y_tree();
    }

    fn update_a11y_tree(&mut self) {
        let doc = self.content.document.clone();
        let focus = self.a11y_focus_id();
        let Some(adapter) = &mut self.a11y_adapter else {
            return;
        };
        adapter.update_if_active(move || {
            if let Some(doc) = &doc {
                build_a11y_tree(doc, focus)
            } else {
                // Empty tree with just a root node
                let root = accesskit::Node::new(accesskit::Role::Document);
                accesskit::TreeUpdate {
                    nodes: vec![(A11Y_ROOT, root)],
                    tree: Some(accesskit::Tree::new(A11Y_ROOT)),
                    focus: A11Y_ROOT,
                }
            }
        });
    }

    fn a11y_focus_id(&self) -> accesskit::NodeId {
        if let (Some(hi), Some(doc)) = (self.focused_heading, &self.content.document) {
            a11y_heading_node_id(doc, hi).unwrap_or(A11Y_ROOT)
        } else {
            A11Y_ROOT
        }
    }
}

impl ApplicationHandler<accesskit_winit::Event> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.render.is_some() {
            return;
        }

        // Window must start invisible for AccessKit adapter creation.
        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Wallets Reader")
                        .with_inner_size(winit::dpi::LogicalSize::new(900.0, 700.0))
                        .with_visible(false),
                )
                .expect("failed to create window"),
        );

        // Create AccessKit adapter before showing the window.
        if let Some(proxy) = self.a11y_proxy.clone() {
            self.a11y_adapter = Some(A11yAdapter::with_event_loop_proxy(&window, proxy));
        }
        window.set_visible(true);

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window.clone()).unwrap();

        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            }))
            .expect("failed to find GPU adapter");

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor::default(),
            None,
        ))
        .expect("failed to create GPU device");

        let size = window.inner_size();
        let config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .expect("surface not supported by adapter");
        surface.configure(&device, &config);

        // Text rendering setup
        let mut font_system = glyphon::FontSystem::new();
        let swash_cache = glyphon::SwashCache::new();
        let cache = glyphon::Cache::new(&device);
        let mut text_atlas =
            glyphon::TextAtlas::new(&device, &queue, &cache, config.format);
        let text_renderer = glyphon::TextRenderer::new(
            &mut text_atlas,
            &device,
            wgpu::MultisampleState::default(),
            None,
        );
        let viewport = glyphon::Viewport::new(&device, &cache);

        // Build document layout
        let palette = self.colour_mode.palette();
        let layout = if let Some(doc) = &self.content.document {
            DocumentLayout::build(doc, &mut font_system, config.width as f32, &palette, self.font_scale)
        } else {
            DocumentLayout::new()
        };

        // Status bar
        let status_text = self.status_text();
        let status_width = config.width as f32 - MARGIN_LEFT * 2.0;
        let status_buffer = make_text_buffer(
            &mut font_system,
            &status_text,
            glyphon::Metrics::new(13.0, 18.0),
            status_width,
            glyphon::Attrs::new().family(glyphon::Family::SansSerif),
        );

        self.render = Some(RenderState {
            window,
            device,
            queue,
            surface,
            config,
            font_system,
            swash_cache,
            text_atlas,
            text_renderer,
            viewport,
            layout,
            status_buffer,
        });
    }

    fn user_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        event: accesskit_winit::Event,
    ) {
        match event.window_event {
            accesskit_winit::WindowEvent::InitialTreeRequested => {
                self.update_a11y_tree();
            }
            accesskit_winit::WindowEvent::ActionRequested(req) => {
                match req.action {
                    accesskit::Action::Focus => {
                        // Find which heading this NodeId corresponds to
                        if let Some(doc) = &self.content.document {
                            let mut heading_idx = 0usize;
                            let mut next_id = 1u64;
                            for block in &doc.blocks {
                                let bid = next_id;
                                next_id += 1;
                                if matches!(block, Block::Heading { .. }) {
                                    if accesskit::NodeId(bid) == req.target {
                                        self.focused_heading = Some(heading_idx);
                                        // Scroll to show the heading
                                        if let Some(render) = &self.render {
                                            if let Some(&bi) = render
                                                .layout
                                                .heading_indices
                                                .get(heading_idx)
                                            {
                                                if let Some(block) =
                                                    render.layout.blocks.get(bi)
                                                {
                                                    self.scroll_offset =
                                                        (block.y - MARGIN_TOP).max(0.0);
                                                }
                                            }
                                        }
                                        self.clamp_scroll();
                                        self.update_a11y_tree();
                                        if let Some(r) = &self.render {
                                            r.window.request_redraw();
                                        }
                                        return;
                                    }
                                    heading_idx += 1;
                                }
                                a11y_skip_children(block, &mut next_id);
                            }
                        }
                    }
                    accesskit::Action::ScrollIntoView => {
                        // Same as Focus for headings
                        if let Some(doc) = &self.content.document {
                            let mut next_id = 1u64;
                            for (i, block) in doc.blocks.iter().enumerate() {
                                let bid = next_id;
                                next_id += 1;
                                if accesskit::NodeId(bid) == req.target {
                                    if let Some(render) = &self.render {
                                        if let Some(lb) = render.layout.blocks.get(i)
                                        {
                                            self.scroll_offset =
                                                (lb.y - MARGIN_TOP).max(0.0);
                                            self.clamp_scroll();
                                        }
                                    }
                                    if let Some(r) = &self.render {
                                        r.window.request_redraw();
                                    }
                                    return;
                                }
                                a11y_skip_children(block, &mut next_id);
                            }
                        }
                    }
                    accesskit::Action::ScrollDown => {
                        self.scroll_offset += SCROLL_STEP;
                        self.clamp_scroll();
                        if let Some(r) = &self.render {
                            r.window.request_redraw();
                        }
                    }
                    accesskit::Action::ScrollUp => {
                        self.scroll_offset -= SCROLL_STEP;
                        self.clamp_scroll();
                        if let Some(r) = &self.render {
                            r.window.request_redraw();
                        }
                    }
                    _ => {}
                }
            }
            accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        // Forward window events to AccessKit adapter before handling.
        if let Some(adapter) = &mut self.a11y_adapter {
            if let Some(render) = &self.render {
                adapter.process_event(&render.window, &event);
            }
        }

        let Some(render) = &mut self.render else {
            return;
        };

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),

            WindowEvent::ModifiersChanged(new_modifiers) => {
                self.modifiers = new_modifiers.state();
            }

            WindowEvent::Resized(new_size) => {
                render.config.width = new_size.width.max(1);
                render.config.height = new_size.height.max(1);
                render.surface.configure(&render.device, &render.config);
                let palette = self.colour_mode.palette();
                if let Some(doc) = &self.content.document {
                    render.layout = DocumentLayout::build(
                        doc,
                        &mut render.font_system,
                        render.config.width as f32,
                        &palette,
                        self.font_scale,
                    );
                }
                self.rebuild_status_bar();
                self.clamp_scroll();
                if let Some(r) = &self.render {
                    r.window.request_redraw();
                }
            }

            WindowEvent::MouseWheel { delta, .. } => {
                match delta {
                    MouseScrollDelta::LineDelta(_, y) => {
                        self.scroll_offset -= y * SCROLL_STEP;
                    }
                    MouseScrollDelta::PixelDelta(pos) => {
                        self.scroll_offset -= pos.y as f32;
                    }
                }
                self.clamp_scroll();
                if let Some(r) = &self.render {
                    r.window.request_redraw();
                }
            }

            WindowEvent::KeyboardInput { event: key_ev, .. } => {
                if key_ev.state == ElementState::Pressed {
                    let viewport_h = render.config.height as f32 - STATUS_BAR_HEIGHT;

                    // Ctrl / Cmd + character shortcuts
                    if let Key::Character(ref c) = key_ev.logical_key {
                        let has_mod = self.modifiers.super_key()
                            || self.modifiers.control_key();
                        if has_mod {
                            match c.as_str() {
                                // Ctrl+T / Cmd+T — cycle colour mode
                                "t" => {
                                    self.colour_mode = self.colour_mode.next();
                                    self.rebuild_layout();
                                    self.clamp_scroll();
                                    if let Some(r) = &self.render {
                                        r.window.request_redraw();
                                    }
                                    return;
                                }
                                // Ctrl+= / Cmd+= — zoom in
                                "=" | "+" => {
                                    self.font_scale = (self.font_scale + SCALE_STEP)
                                        .min(SCALE_MAX);
                                    self.rebuild_layout();
                                    self.clamp_scroll();
                                    if let Some(r) = &self.render {
                                        r.window.request_redraw();
                                    }
                                    return;
                                }
                                // Ctrl+- / Cmd+- — zoom out
                                "-" => {
                                    self.font_scale = (self.font_scale - SCALE_STEP)
                                        .max(SCALE_MIN);
                                    self.rebuild_layout();
                                    self.clamp_scroll();
                                    if let Some(r) = &self.render {
                                        r.window.request_redraw();
                                    }
                                    return;
                                }
                                // Ctrl+0 / Cmd+0 — reset zoom
                                "0" => {
                                    self.font_scale = SCALE_DEFAULT;
                                    self.rebuild_layout();
                                    self.clamp_scroll();
                                    if let Some(r) = &self.render {
                                        r.window.request_redraw();
                                    }
                                    return;
                                }
                                _ => {}
                            }
                        }
                    }

                    match key_ev.logical_key {
                        // Section jump: Tab / Shift-Tab cycles headings
                        Key::Named(NamedKey::Tab) => {
                            let count = render.layout.heading_indices.len();
                            if count > 0 {
                                let next = if self.modifiers.shift_key() {
                                    // Previous heading
                                    match self.focused_heading {
                                        Some(i) if i > 0 => Some(i - 1),
                                        Some(_) => Some(count - 1),
                                        None => Some(count - 1),
                                    }
                                } else {
                                    // Next heading
                                    match self.focused_heading {
                                        Some(i) if i + 1 < count => Some(i + 1),
                                        Some(_) => Some(0),
                                        None => Some(0),
                                    }
                                };
                                self.focused_heading = next;
                                // Scroll to show the focused heading
                                if let Some(hi) = next {
                                    if let Some(&bi) =
                                        render.layout.heading_indices.get(hi)
                                    {
                                        if let Some(block) =
                                            render.layout.blocks.get(bi)
                                        {
                                            let target = block.y - MARGIN_TOP;
                                            self.scroll_offset = target.max(0.0);
                                        }
                                    }
                                }
                            }
                        }
                        // Escape clears heading focus
                        Key::Named(NamedKey::Escape) => {
                            self.focused_heading = None;
                        }
                        Key::Named(NamedKey::ArrowUp) => {
                            self.scroll_offset -= SCROLL_STEP;
                        }
                        Key::Named(NamedKey::ArrowDown) => {
                            self.scroll_offset += SCROLL_STEP;
                        }
                        Key::Named(NamedKey::PageUp) => {
                            self.scroll_offset -= viewport_h * SCROLL_PAGE_FACTOR;
                        }
                        Key::Named(NamedKey::PageDown) => {
                            self.scroll_offset += viewport_h * SCROLL_PAGE_FACTOR;
                        }
                        Key::Named(NamedKey::Home) => {
                            self.scroll_offset = 0.0;
                        }
                        Key::Named(NamedKey::End) => {
                            let max =
                                (render.layout.total_height - viewport_h).max(0.0);
                            self.scroll_offset = max;
                        }
                        Key::Named(NamedKey::Space) => {
                            self.scroll_offset += viewport_h * SCROLL_PAGE_FACTOR;
                        }
                        _ => return,
                    }
                    self.clamp_scroll();
                    self.update_a11y_tree();
                    if let Some(r) = &self.render {
                        r.window.request_redraw();
                    }
                }
            }

            WindowEvent::RedrawRequested => {
                let palette = self.colour_mode.palette();

                render.viewport.update(
                    &render.queue,
                    glyphon::Resolution {
                        width: render.config.width,
                        height: render.config.height,
                    },
                );

                // Determine which block index is the focused heading (if any)
                let focused_block_index = self.focused_heading.and_then(|hi| {
                    render.layout.heading_indices.get(hi).copied()
                });

                // Collect visible text areas — document blocks offset
                // below status bar.
                let viewport_h = render.config.height as f32;
                let doc_top = STATUS_BAR_HEIGHT;
                let mut visible: Vec<glyphon::TextArea> = render
                    .layout
                    .blocks
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| {
                        let top = b.y - self.scroll_offset + doc_top;
                        let bottom = top + b.height;
                        bottom > doc_top && top < viewport_h
                    })
                    .map(|(i, b)| {
                        let color = if Some(i) == focused_block_index {
                            palette.focus
                        } else {
                            b.color
                        };
                        glyphon::TextArea {
                            buffer: &b.buffer,
                            left: b.x,
                            top: b.y - self.scroll_offset + doc_top,
                            scale: 1.0,
                            bounds: glyphon::TextBounds {
                                left: 0,
                                top: doc_top as i32,
                                right: render.config.width as i32,
                                bottom: render.config.height as i32,
                            },
                            default_color: color,
                            custom_glyphs: &[],
                        }
                    })
                    .collect();

                // Status bar — fixed at top, not affected by scroll.
                visible.push(glyphon::TextArea {
                    buffer: &render.status_buffer,
                    left: MARGIN_LEFT,
                    top: STATUS_BAR_PADDING,
                    scale: 1.0,
                    bounds: glyphon::TextBounds {
                        left: 0,
                        top: 0,
                        right: render.config.width as i32,
                        bottom: STATUS_BAR_HEIGHT as i32,
                    },
                    default_color: palette.subdued,
                    custom_glyphs: &[],
                });

                render
                    .text_renderer
                    .prepare(
                        &render.device,
                        &render.queue,
                        &mut render.font_system,
                        &mut render.text_atlas,
                        &render.viewport,
                        visible,
                        &mut render.swash_cache,
                    )
                    .unwrap();

                let frame = render.surface.get_current_texture().unwrap();
                let view = frame
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());

                let mut encoder = render
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());

                {
                    let mut pass =
                        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: None,
                            color_attachments: &[Some(
                                wgpu::RenderPassColorAttachment {
                                    view: &view,
                                    resolve_target: None,
                                    ops: wgpu::Operations {
                                        load: wgpu::LoadOp::Clear(palette.background),
                                        store: wgpu::StoreOp::Store,
                                    },
                                },
                            )],
                            depth_stencil_attachment: None,
                            ..Default::default()
                        });

                    render
                        .text_renderer
                        .render(&render.text_atlas, &render.viewport, &mut pass)
                        .unwrap();
                }

                render.queue.submit(Some(encoder.finish()));
                frame.present();
                render.text_atlas.trim();
            }

            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_colour_mode_cycles() {
        let mode = ColourMode::Light;
        assert_eq!(mode.next(), ColourMode::Dark);
        assert_eq!(mode.next().next(), ColourMode::HighContrast);
        assert_eq!(mode.next().next().next(), ColourMode::Light);
    }

    #[test]
    fn test_light_palette_white_background() {
        let p = ColourMode::Light.palette();
        assert_eq!(p.background.r, 1.0);
        assert_eq!(p.background.g, 1.0);
        assert_eq!(p.background.b, 1.0);
    }

    #[test]
    fn test_dark_palette_dark_background() {
        let p = ColourMode::Dark.palette();
        assert!(p.background.r < 0.2);
        assert!(p.background.g < 0.2);
        assert!(p.background.b < 0.2);
    }

    #[test]
    fn test_high_contrast_palette_pure_black_background() {
        let p = ColourMode::HighContrast.palette();
        assert_eq!(p.background.r, 0.0);
        assert_eq!(p.background.g, 0.0);
        assert_eq!(p.background.b, 0.0);
    }

    /// Simulate heading focus cycling without needing a GPU.
    /// Uses the same logic as the Tab handler.
    fn cycle_focus(current: Option<usize>, count: usize, forward: bool) -> Option<usize> {
        if count == 0 {
            return None;
        }
        if forward {
            match current {
                Some(i) if i + 1 < count => Some(i + 1),
                Some(_) => Some(0),
                None => Some(0),
            }
        } else {
            match current {
                Some(i) if i > 0 => Some(i - 1),
                Some(_) => Some(count - 1),
                None => Some(count - 1),
            }
        }
    }

    #[test]
    fn test_focus_forward_from_none() {
        assert_eq!(cycle_focus(None, 5, true), Some(0));
    }

    #[test]
    fn test_focus_forward_wraps() {
        assert_eq!(cycle_focus(Some(4), 5, true), Some(0));
    }

    #[test]
    fn test_focus_forward_increments() {
        assert_eq!(cycle_focus(Some(2), 5, true), Some(3));
    }

    #[test]
    fn test_focus_backward_from_none() {
        assert_eq!(cycle_focus(None, 5, false), Some(4));
    }

    #[test]
    fn test_focus_backward_wraps() {
        assert_eq!(cycle_focus(Some(0), 5, false), Some(4));
    }

    #[test]
    fn test_focus_backward_decrements() {
        assert_eq!(cycle_focus(Some(3), 5, false), Some(2));
    }

    #[test]
    fn test_focus_empty_headings() {
        assert_eq!(cycle_focus(None, 0, true), None);
        assert_eq!(cycle_focus(Some(0), 0, true), None);
    }

    #[test]
    fn test_scale_clamps_to_min() {
        let mut scale = SCALE_MIN;
        scale = (scale - SCALE_STEP).max(SCALE_MIN);
        assert_eq!(scale, SCALE_MIN);
    }

    #[test]
    fn test_scale_clamps_to_max() {
        let mut scale = SCALE_MAX;
        scale = (scale + SCALE_STEP).min(SCALE_MAX);
        assert_eq!(scale, SCALE_MAX);
    }

    #[test]
    fn test_scale_default_is_1() {
        assert_eq!(SCALE_DEFAULT, 1.0);
    }

    #[test]
    fn test_scaled_multiplies_metrics() {
        let m = scaled(18.0, 26.0, 2.0);
        assert_eq!(m.font_size, 36.0);
        assert_eq!(m.line_height, 52.0);
    }

    #[test]
    fn test_scaled_identity_at_1() {
        let m = scaled(18.0, 26.0, 1.0);
        assert_eq!(m.font_size, 18.0);
        assert_eq!(m.line_height, 26.0);
    }

    // Accessibility tree tests (0.15)

    fn sample_doc() -> wallets_core::Document {
        wallets_core::Document {
            title: "Test Document".to_string(),
            subtitle: None,
            byline: None,
            toc: Vec::new(),
            blocks: vec![
                Block::Heading {
                    level: 1,
                    text: vec![Inline::Text("Introduction".to_string())],
                    anchor: "introduction".to_string(),
                },
                Block::Paragraph(vec![Inline::Text("Hello world.".to_string())]),
                Block::Heading {
                    level: 2,
                    text: vec![Inline::Text("Details".to_string())],
                    anchor: "details".to_string(),
                },
                Block::UnorderedList(vec![wallets_core::ListItem {
                    content: vec![Block::Paragraph(vec![Inline::Text(
                        "Item one".to_string(),
                    )])],
                }]),
                Block::CodeBlock {
                    language: Some("rust".to_string()),
                    code: "fn main() {}".to_string(),
                },
                Block::ThematicBreak,
            ],
            references: Vec::new(),
        }
    }

    #[test]
    fn test_a11y_tree_has_root_document() {
        let doc = sample_doc();
        let tree = build_a11y_tree(&doc, A11Y_ROOT);
        assert!(tree.tree.is_some(), "initial tree must include Tree metadata");
        assert_eq!(tree.tree.unwrap().root, A11Y_ROOT);
        // Root node should be Document role
        let root_node = tree.nodes.iter().find(|(id, _)| *id == A11Y_ROOT);
        assert!(root_node.is_some(), "root node must be present");
        assert_eq!(root_node.unwrap().1.role(), accesskit::Role::Document);
    }

    #[test]
    fn test_a11y_tree_maps_block_roles() {
        let doc = sample_doc();
        let tree = build_a11y_tree(&doc, A11Y_ROOT);
        // Collect roles (skip root)
        let roles: Vec<accesskit::Role> = tree
            .nodes
            .iter()
            .filter(|(id, _)| *id != A11Y_ROOT)
            .map(|(_, n)| n.role())
            .collect();
        assert!(roles.contains(&accesskit::Role::Heading));
        assert!(roles.contains(&accesskit::Role::Paragraph));
        assert!(roles.contains(&accesskit::Role::List));
        assert!(roles.contains(&accesskit::Role::ListItem));
        assert!(roles.contains(&accesskit::Role::Code));
        assert!(roles.contains(&accesskit::Role::Splitter));
    }

    #[test]
    fn test_a11y_heading_has_level() {
        let doc = sample_doc();
        let tree = build_a11y_tree(&doc, A11Y_ROOT);
        // First heading should have level 1
        let h1 = tree.nodes.iter().find(|(_, n)| {
            n.role() == accesskit::Role::Heading && n.level() == Some(1)
        });
        assert!(h1.is_some(), "should have a level-1 heading");
        // Second heading should have level 2
        let h2 = tree.nodes.iter().find(|(_, n)| {
            n.role() == accesskit::Role::Heading && n.level() == Some(2)
        });
        assert!(h2.is_some(), "should have a level-2 heading");
    }

    #[test]
    fn test_a11y_heading_has_label() {
        let doc = sample_doc();
        let tree = build_a11y_tree(&doc, A11Y_ROOT);
        let heading = tree.nodes.iter().find(|(_, n)| {
            n.role() == accesskit::Role::Heading && n.label() == Some("Introduction")
        });
        assert!(heading.is_some(), "heading should have label 'Introduction'");
    }

    #[test]
    fn test_a11y_heading_node_id_lookup() {
        let doc = sample_doc();
        // First heading (index 0) should resolve to NodeId(1)
        let id = a11y_heading_node_id(&doc, 0);
        assert_eq!(id, Some(accesskit::NodeId(1)));
        // Second heading (index 1) should resolve to NodeId(3)
        let id = a11y_heading_node_id(&doc, 1);
        assert_eq!(id, Some(accesskit::NodeId(3)));
        // Out of range
        let id = a11y_heading_node_id(&doc, 99);
        assert_eq!(id, None);
    }

    #[test]
    fn test_a11y_focus_defaults_to_root() {
        let doc = sample_doc();
        let tree = build_a11y_tree(&doc, A11Y_ROOT);
        assert_eq!(tree.focus, A11Y_ROOT);
    }

    // Status bar tests (0.16)

    #[test]
    fn test_status_text_format() {
        let app = App::new(ViewContent::new(), "hello://".to_string());
        let text = app.status_text();
        assert!(text.contains("hello://"), "should contain URI");
        assert!(text.contains("Light"), "should contain colour mode name");
        assert!(text.contains("100%"), "should contain scale percentage");
    }

    #[test]
    fn test_status_text_reflects_mode_change() {
        let mut app = App::new(ViewContent::new(), "hello://".to_string());
        app.colour_mode = ColourMode::Dark;
        let text = app.status_text();
        assert!(text.contains("Dark"), "should reflect dark mode");
    }

    #[test]
    fn test_status_text_reflects_scale_change() {
        let mut app = App::new(ViewContent::new(), "hello://".to_string());
        app.font_scale = 1.5;
        let text = app.status_text();
        assert!(text.contains("150%"), "should reflect 150% scale");
    }

    #[test]
    fn test_a11y_focus_on_heading() {
        let doc = sample_doc();
        let heading_id = a11y_heading_node_id(&doc, 0).unwrap();
        let tree = build_a11y_tree(&doc, heading_id);
        assert_eq!(tree.focus, heading_id);
    }
}
