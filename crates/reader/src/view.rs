use std::sync::Arc;

use accesskit_winit::Adapter as A11yAdapter;
use wallets_core::{Block, Document, Inline, ViewToolkit};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::platform::macos::WindowAttributesExtMacOS;
use winit::window::{Window, WindowId};

use crate::userland::{
    InputFocus, NavButton, UserlandState, CURSOR_BLINK_INTERVAL, CURSOR_WIDTH,
    DROPUP_CORNER_RADIUS, DROPUP_ITEM_HEIGHT, DROPUP_PADDING, NAV_BUTTON_GAP, NAV_BUTTON_SIZE,
    PROGRESS_BAR_HEIGHT, PROTOCOL_SELECTOR_GAP, PROTOCOL_SELECTOR_PAD_H, REGISTERED_SCHEMES,
    STATUS_BAR_GUTTER, STATUS_BAR_HEIGHT_SINGLE, STATUS_BAR_INSET, STATUS_BAR_PADDING,
    WALLETS_BUTTON_SIZE,
};

// ---------------------------------------------------------------------------
// Embedded fonts (ET Book)
// ---------------------------------------------------------------------------

const ET_BOOK_ROMAN: &[u8] = include_bytes!("../fonts/et-book-roman-line-figures.otf");
const ET_BOOK_BOLD: &[u8] = include_bytes!("../fonts/et-book-bold-line-figures.otf");
const ET_BOOK_ITALIC: &[u8] = include_bytes!("../fonts/et-book-display-italic-old-style-figures.otf");
const PHOSPHOR_LIGHT: &[u8] = include_bytes!("../fonts/phosphor-light.ttf");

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
                    r: 0.98,
                    g: 0.976,
                    b: 0.957,
                    a: 1.0,
                },
                foreground: glyphon::Color::rgb(34, 34, 34),
                heading: glyphon::Color::rgb(0, 0, 0),
                link: glyphon::Color::rgb(88, 88, 88),
                code: glyphon::Color::rgb(51, 51, 51),
                subdued: glyphon::Color::rgb(120, 120, 120),
                separator: glyphon::Color::rgb(190, 190, 190),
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

const MARGIN_LEFT: f32 = 80.0;
const MARGIN_TOP: f32 = 60.0;
const MARGIN_RIGHT: f32 = 80.0;
const BLOCK_SPACING: f32 = 22.0;
const HEADING_SPACE_ABOVE: f32 = 28.0;
const MAX_CONTENT_WIDTH: f32 = 580.0;
const LIST_INDENT: f32 = 24.0;
const QUOTE_INDENT: f32 = 24.0;
const SCROLL_STEP: f32 = 40.0;
// TODO(4.5): make configurable via UX Pack / settings.
const SCROLL_PAGE_FACTOR: f32 = 0.5;
const SCALE_STEP: f32 = 0.1;
const SCALE_MIN: f32 = 0.75;
const SCALE_MAX: f32 = 4.0;
const SCALE_DEFAULT: f32 = 1.0;
const CODE_BLOCK_PADDING: f32 = 12.0;
const TITLEBAR_FADE_HEIGHT: f32 = 38.0;
const TITLEBAR_FADE_STEPS: usize = 16;
const SCROLL_ANIM_DURATION: f32 = 0.25; // seconds

/// A single underline segment for a link span.
#[derive(Clone)]
struct UnderlineRect {
    x: f32,
    width: f32,
    y: f32,
}

/// A clickable link region within a LayoutBlock.
struct LinkSpan {
    /// Bounding rectangles for this link (may span multiple lines).
    rects: Vec<UnderlineRect>,
    /// The target URL.
    url: String,
}

struct LayoutBlock {
    buffer: glyphon::Buffer,
    x: f32,
    y: f32,
    height: f32,
    color: glyphon::Color,
    /// Whether this block has separator lines above and below (e.g. code blocks).
    has_separators: bool,
    /// Underline rects for link spans, relative to the block's (x, y).
    underlines: Vec<UnderlineRect>,
    /// Clickable link regions with associated URLs.
    links: Vec<LinkSpan>,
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
        dpi_scale: f32,
        source_base: &str,
    ) -> Self {
        let mut layout = Self::new();
        let d = dpi_scale;
        let margin_left = MARGIN_LEFT * d;
        let margin_top = MARGIN_TOP * d;
        let margin_right = MARGIN_RIGHT * d;
        let block_spacing = BLOCK_SPACING * d;
        let heading_space = HEADING_SPACE_ABOVE * d;
        let max_width = MAX_CONTENT_WIDTH * d;
        let effective_scale = scale * dpi_scale;
        let content_width = (viewport_width - margin_left - margin_right).min(max_width);
        let mut y = margin_top;

        let m = LayoutMetrics {
            margin_left,
            block_spacing,
            heading_space,
            dpi_scale: d,
        };

        // Title
        if !document.title.is_empty() {
            let buf = make_text_buffer(
                font_system,
                &document.title,
                scaled(35.0, 44.0, effective_scale),
                content_width,
                glyphon::Attrs::new()
                    .family(glyphon::Family::Name("Georgia")),
            );
            let h = buffer_height(&buf);
            if h > 0.0 {
                layout.blocks.push(LayoutBlock {
                    buffer: buf,
                    x: margin_left,
                    y,
                    height: h,
                    color: palette.heading,
                    has_separators: false,
                    underlines: Vec::new(),
                    links: Vec::new(),
                });
                y += h + block_spacing;
            }
        }

        // Subtitle
        if let Some(subtitle) = &document.subtitle {
            let buf = make_text_buffer(
                font_system,
                subtitle,
                scaled(22.0, 31.0, effective_scale),
                content_width,
                glyphon::Attrs::new()
                    .family(glyphon::Family::Name("Georgia"))
                    .style(glyphon::Style::Italic),
            );
            let h = buffer_height(&buf);
            if h > 0.0 {
                layout.blocks.push(LayoutBlock {
                    buffer: buf,
                    x: margin_left,
                    y,
                    height: h,
                    color: palette.subdued,
                    has_separators: false,
                    underlines: Vec::new(),
                    links: Vec::new(),
                });
                y += h + block_spacing;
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
                let text = text.to_uppercase();
                let buf = make_text_buffer(
                    font_system,
                    &text,
                    scaled(12.0, 20.0, effective_scale),
                    content_width,
                    glyphon::Attrs::new()
                        .family(glyphon::Family::SansSerif)
                        .stretch(glyphon::Stretch::Normal),
                );
                let h = buffer_height(&buf);
                if h > 0.0 {
                    layout.blocks.push(LayoutBlock {
                        buffer: buf,
                        x: margin_left,
                        y,
                        height: h,
                        color: palette.subdued,
                        has_separators: false,
                        underlines: Vec::new(),
                        links: Vec::new(),
                    });
                    y += h + block_spacing * 1.5;
                }
            }
        }

        // Body blocks
        for block in &document.blocks {
            y = layout.layout_block(
                font_system,
                block,
                content_width,
                y,
                0.0,
                palette,
                effective_scale,
                &m,
                source_base,
            );
        }

        layout.total_height = y + margin_top;
        layout
    }

    /// Reflow existing buffers to a new viewport width.
    ///
    /// Unlike `build`, this does NOT re-create buffers or re-run HarfBuzz
    /// shaping. It calls `set_size` + `shape_until_scroll` on each existing
    /// buffer, which only re-runs line breaking with already-shaped glyphs,
    /// then recomputes y positions from the new heights.
    fn reflow(
        &mut self,
        font_system: &mut glyphon::FontSystem,
        viewport_width: f32,
        dpi_scale: f32,
    ) {
        if self.blocks.is_empty() {
            return;
        }

        let margin_left = MARGIN_LEFT * dpi_scale;
        let margin_right = MARGIN_RIGHT * dpi_scale;
        let max_width = MAX_CONTENT_WIDTH * dpi_scale;
        let content_width = (viewport_width - margin_left - margin_right).min(max_width);

        // Capture inter-block gaps before heights change.
        let mut gaps: Vec<f32> = Vec::with_capacity(self.blocks.len());
        let mut prev_bottom = 0.0f32;
        for block in &self.blocks {
            gaps.push(block.y - prev_bottom);
            prev_bottom = block.y + block.height;
        }
        let trailing = self.total_height - prev_bottom;

        // Update buffer widths and re-run line breaking.
        for block in &mut self.blocks {
            let left_offset = block.x - margin_left;
            let available = (content_width - left_offset).max(100.0);
            block.buffer.set_size(font_system, Some(available), None);
            block.buffer.shape_until_scroll(font_system, false);
            block.height = buffer_height(&block.buffer);
        }

        // Recompute y positions with the preserved gaps.
        let mut y = 0.0f32;
        for (i, block) in self.blocks.iter_mut().enumerate() {
            y += gaps[i];
            block.y = y;
            y += block.height;
        }

        self.total_height = y + trailing;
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
        m: &LayoutMetrics,
        source_base: &str,
    ) -> f32 {
        let x = m.margin_left + left_offset;
        let available = (content_width - left_offset).max(100.0);
        let d = m.dpi_scale;

        match block {
            Block::Heading { text, level, .. } => {
                y += m.heading_space;
                let metrics = match level {
                    1 => scaled(31.0, 40.0, scale),
                    2 => scaled(26.0, 35.0, scale),
                    3 => scaled(23.0, 31.0, scale),
                    _ => scaled(20.0, 31.0, scale),
                };
                let heading_attrs = match level {
                    1 => glyphon::Attrs::new()
                        .family(glyphon::Family::Name("ETBookOT"))
                        .weight(glyphon::Weight::BOLD),
                    2 => glyphon::Attrs::new()
                        .family(glyphon::Family::Name("ETBookOT"))
                        .weight(glyphon::Weight::SEMIBOLD),
                    _ => glyphon::Attrs::new()
                        .family(glyphon::Family::Name("ETBookOT"))
                        .weight(glyphon::Weight::NORMAL)
                        .style(glyphon::Style::Italic),
                };
                let (buf, link_urls) = make_inline_buffer(
                    font_system,
                    text,
                    metrics,
                    available,
                    heading_attrs,
                    palette.link,
                    source_base,
                );
                let (underlines, links) = collect_link_geometry(&buf, &link_urls);
                let h = buffer_height(&buf);
                if h > 0.0 {
                    self.blocks.push(LayoutBlock {
                        buffer: buf,
                        x,
                        y,
                        height: h,
                        color: palette.heading,
                        has_separators: false,
                        underlines,
                        links,
                    });
                    self.heading_indices.push(self.blocks.len() - 1);
                    y += h;
                }
                y + m.block_spacing
            }

            Block::Paragraph(inlines) => {
                let (buf, link_urls) = make_inline_buffer(
                    font_system,
                    inlines,
                    scaled(20.0, 31.0, scale),
                    available,
                    glyphon::Attrs::new().family(glyphon::Family::Name("ETBookOT")),
                    palette.link,
                    source_base,
                );
                let (underlines, links) = collect_link_geometry(&buf, &link_urls);
                let h = buffer_height(&buf);
                if h > 0.0 {
                    self.blocks.push(LayoutBlock {
                        buffer: buf,
                        x,
                        y,
                        height: h,
                        color: palette.foreground,
                        has_separators: false,
                        underlines,
                        links,
                    });
                    y += h;
                }
                y + m.block_spacing
            }

            Block::Image { alt, .. } => {
                // TODO(0.7): render actual images once image loading is implemented
                let placeholder = format!("[Image: {alt}]");
                let buf = make_text_buffer(
                    font_system,
                    &placeholder,
                    scaled(15.0, 22.0, scale),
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
                        has_separators: false,
                        underlines: Vec::new(),
                        links: Vec::new(),
                    });
                    y += h;
                }
                y + m.block_spacing
            }

            Block::Figure { alt, caption, .. } => {
                // Image placeholder
                let placeholder = format!("[Figure: {alt}]");
                let buf = make_text_buffer(
                    font_system,
                    &placeholder,
                    scaled(15.0, 22.0, scale),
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
                        has_separators: false,
                        underlines: Vec::new(),
                        links: Vec::new(),
                    });
                    y += h + 4.0 * d;
                }

                // Caption
                if !caption.is_empty() {
                    let (buf, link_urls) = make_inline_buffer(
                        font_system,
                        caption,
                        scaled(15.0, 22.0, scale),
                        available,
                        glyphon::Attrs::new()
                            .family(glyphon::Family::SansSerif)
                            .style(glyphon::Style::Italic),
                        palette.link,
                        source_base,
                    );
                    let (underlines, links) = collect_link_geometry(&buf, &link_urls);
                    let h = buffer_height(&buf);
                    if h > 0.0 {
                        self.blocks.push(LayoutBlock {
                            buffer: buf,
                            x,
                            y,
                            height: h,
                            color: palette.subdued,
                            has_separators: false,
                            underlines,
                            links,
                        });
                        y += h;
                    }
                }
                y + m.block_spacing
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
                        m,
                        source_base,
                    );
                }
                y + m.block_spacing * 0.5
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
                        m,
                        source_base,
                    );
                }
                y + m.block_spacing * 0.5
            }

            Block::BlockQuote(blocks) => {
                // TODO(0.7): render vertical bar indicator on left edge
                let quote_indent = QUOTE_INDENT * d;
                for block in blocks {
                    y = self.layout_block(
                        font_system,
                        block,
                        content_width,
                        y,
                        left_offset + quote_indent,
                        palette,
                        scale,
                        m,
                        source_base,
                    );
                }
                y
            }

            Block::CodeBlock { code, .. } => {
                let pad = CODE_BLOCK_PADDING * d;
                let code_available = (available - pad * 2.0).max(100.0);
                y += pad; // top padding
                let buf = make_text_buffer(
                    font_system,
                    code,
                    scaled(16.5, 23.0, scale),
                    code_available,
                    glyphon::Attrs::new().family(glyphon::Family::Monospace),
                );
                let h = buffer_height(&buf);
                if h > 0.0 {
                    self.blocks.push(LayoutBlock {
                        buffer: buf,
                        x: x + pad,
                        y,
                        height: h,
                        color: palette.code,
                        has_separators: true,
                        underlines: Vec::new(),
                        links: Vec::new(),
                    });
                    y += h + pad; // bottom padding
                }
                y + m.block_spacing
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
                    scaled(16.5, 23.0, scale),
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
                        has_separators: false,
                        underlines: Vec::new(),
                        links: Vec::new(),
                    });
                    y += h;
                }
                y + m.block_spacing
            }

            Block::ThematicBreak => {
                let rule = "\u{2500}".repeat(40);
                let buf = make_text_buffer(
                    font_system,
                    &rule,
                    scaled(15.0, 22.0, scale),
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
                        has_separators: false,
                        underlines: Vec::new(),
                        links: Vec::new(),
                    });
                    y += h;
                }
                y + m.block_spacing
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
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
        m: &LayoutMetrics,
        source_base: &str,
    ) -> f32 {
        let list_indent = LIST_INDENT * m.dpi_scale;
        let item_x = m.margin_left + left_offset + list_indent;
        let item_width = (content_width - left_offset - list_indent).max(100.0);

        let mut first = true;
        for block in &item.content {
            if first {
                first = false;
                if let Block::Paragraph(inlines) = block {
                    let mut prefixed = vec![Inline::Text(prefix.to_string())];
                    prefixed.extend(inlines.iter().cloned());
                    let (buf, link_urls) = make_inline_buffer(
                        font_system,
                        &prefixed,
                        scaled(20.0, 31.0, scale),
                        item_width,
                        glyphon::Attrs::new().family(glyphon::Family::Name("ETBookOT")),
                        palette.link,
                        source_base,
                    );
                    let (underlines, links) = collect_link_geometry(&buf, &link_urls);
                    let h = buffer_height(&buf);
                    if h > 0.0 {
                        self.blocks.push(LayoutBlock {
                            buffer: buf,
                            x: item_x,
                            y,
                            height: h,
                            color: palette.foreground,
                            has_separators: false,
                            underlines,
                            links,
                        });
                        y += h + 4.0 * m.dpi_scale;
                    }
                    continue;
                }
            }
            y = self.layout_block(
                font_system,
                block,
                content_width,
                y,
                left_offset + list_indent,
                palette,
                scale,
                m,
                source_base,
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

/// Build a glyphon::Buffer from inlines with rich text spans.
/// Returns `(buffer, link_urls)` where `link_urls` is the URL table for link geometry.
fn make_inline_buffer(
    font_system: &mut glyphon::FontSystem,
    inlines: &[Inline],
    metrics: glyphon::Metrics,
    width: f32,
    base_attrs: glyphon::Attrs,
    link_color: glyphon::Color,
    source_base: &str,
) -> (glyphon::Buffer, Vec<String>) {
    let (spans, link_urls) = inlines_to_rich_spans(inlines, base_attrs, link_color, metrics, source_base);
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
    (buf, link_urls)
}

fn scaled(font_size: f32, line_height: f32, scale: f32) -> glyphon::Metrics {
    glyphon::Metrics::new(font_size * scale, line_height * scale)
}

fn status_bar_metrics(dpi_scale: f32) -> glyphon::Metrics {
    glyphon::Metrics::new(16.0 * dpi_scale, 23.0 * dpi_scale)
}

/// Measure the horizontal width of text in a buffer up to a byte offset.
/// Used for positioning the cursor in the editable URL input.
fn measure_text_width_to_offset(buffer: &glyphon::Buffer, byte_offset: usize) -> f32 {
    let mut max_x = 0.0f32;
    for run in buffer.layout_runs() {
        for glyph in run.glyphs.iter() {
            // glyph.start is the byte offset into the original text.
            match glyph.start.cmp(&byte_offset) {
                std::cmp::Ordering::Less => max_x = max_x.max(glyph.x + glyph.w),
                std::cmp::Ordering::Equal => return glyph.x,
                std::cmp::Ordering::Greater => {}
            }
        }
    }
    max_x
}

fn buffer_height(buffer: &glyphon::Buffer) -> f32 {
    buffer
        .layout_runs()
        .last()
        .map(|run| run.line_top + run.line_height)
        .unwrap_or(0.0)
}

/// Scaled layout constants passed through the layout tree.
struct LayoutMetrics {
    margin_left: f32,
    block_spacing: f32,
    heading_space: f32,
    dpi_scale: f32,
}

/// Collect underline rects and link spans from a buffer.
///
/// Glyphs with metadata > 0 are links. The metadata value minus one indexes
/// into `link_urls` to get the target URL.
fn collect_link_geometry(
    buffer: &glyphon::Buffer,
    link_urls: &[String],
) -> (Vec<UnderlineRect>, Vec<LinkSpan>) {
    let mut underlines = Vec::new();
    // Accumulate rects per link index, then convert to LinkSpans.
    let mut link_rects: Vec<Vec<UnderlineRect>> = vec![Vec::new(); link_urls.len()];

    for run in buffer.layout_runs() {
        // Position the underline just below the baseline, cutting through
        // descenders (g, y, p). The baseline sits at roughly 78% of line height.
        let underline_y = run.line_top + run.line_height * 0.78;
        let mut span_start: Option<f32> = None;
        let mut span_end: f32 = 0.0;
        let mut current_link: usize = 0; // metadata value of current span

        for glyph in run.glyphs.iter() {
            if glyph.metadata > 0 {
                if span_start.is_none() || glyph.metadata != current_link {
                    // Flush previous span if switching link
                    if let Some(start) = span_start.take() {
                        let rect = UnderlineRect {
                            x: start,
                            width: span_end - start,
                            y: underline_y,
                        };
                        underlines.push(UnderlineRect {
                            x: rect.x,
                            width: rect.width,
                            y: rect.y,
                        });
                        let idx = current_link - 1;
                        if idx < link_rects.len() {
                            link_rects[idx].push(rect);
                        }
                    }
                    span_start = Some(glyph.x);
                    current_link = glyph.metadata;
                }
                span_end = glyph.x + glyph.w;
            } else if let Some(start) = span_start.take() {
                let rect = UnderlineRect {
                    x: start,
                    width: span_end - start,
                    y: underline_y,
                };
                underlines.push(UnderlineRect {
                    x: rect.x,
                    width: rect.width,
                    y: rect.y,
                });
                let idx = current_link - 1;
                if idx < link_rects.len() {
                    link_rects[idx].push(rect);
                }
            }
        }
        if let Some(start) = span_start {
            let rect = UnderlineRect {
                x: start,
                width: span_end - start,
                y: underline_y,
            };
            underlines.push(UnderlineRect {
                x: rect.x,
                width: rect.width,
                y: rect.y,
            });
            let idx = current_link - 1;
            if idx < link_rects.len() {
                link_rects[idx].push(rect);
            }
        }
    }

    let links = link_rects
        .into_iter()
        .zip(link_urls.iter())
        .filter(|(rects, _)| !rects.is_empty())
        .map(|(rects, url)| LinkSpan {
            rects,
            url: url.clone(),
        })
        .collect();

    (underlines, links)
}

// ---------------------------------------------------------------------------
// Inline → rich text spans
// ---------------------------------------------------------------------------

/// Convert inlines to rich text spans.
/// Returns `(spans, link_urls)` where `link_urls[i]` is the URL for metadata `i + 1`.
fn inlines_to_rich_spans<'a>(
    inlines: &[Inline],
    base: glyphon::Attrs<'a>,
    link_color: glyphon::Color,
    metrics: glyphon::Metrics,
    source_base: &str,
) -> (Vec<(String, glyphon::Attrs<'a>)>, Vec<String>) {
    let mut spans = Vec::new();
    let mut link_urls = Vec::new();
    for inline in inlines {
        inline_to_span(inline, base, link_color, metrics, source_base, &mut spans, &mut link_urls);
    }
    (spans, link_urls)
}

fn inline_to_span<'a>(
    inline: &Inline,
    attrs: glyphon::Attrs<'a>,
    link_color: glyphon::Color,
    metrics: glyphon::Metrics,
    source_base: &str,
    spans: &mut Vec<(String, glyphon::Attrs<'a>)>,
    link_urls: &mut Vec<String>,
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
                inline_to_span(child, bold, link_color, metrics, source_base, spans, link_urls);
            }
        }
        Inline::Emphasis(children) => {
            let italic = attrs.style(glyphon::Style::Italic);
            for child in children {
                inline_to_span(child, italic, link_color, metrics, source_base, spans, link_urls);
            }
        }
        Inline::Link { content, url } => {
            let link_index = link_urls.len();
            link_urls.push(url.clone());
            let link = attrs.color(link_color).metadata(link_index + 1);
            for child in content {
                inline_to_span(child, link, link_color, metrics, source_base, spans, link_urls);
            }
            // Append an external link indicator only for links to a different domain.
            let is_web = url.starts_with("http://") || url.starts_with("https://");
            let is_external = is_web
                && (source_base.is_empty() || !url.starts_with(source_base));
            if is_external {
                let icon_metrics = glyphon::Metrics::new(
                    metrics.font_size * 0.9,
                    metrics.line_height,
                );
                let icon_attrs = link
                    .family(glyphon::Family::Name("phosphor-light"))
                    .style(glyphon::Style::Normal)
                    .weight(glyphon::Weight::NORMAL)
                    .metrics(icon_metrics);
                spans.push((
                    format!("\u{2009}{}", crate::icons::ARROW_SQUARE_OUT),
                    icon_attrs,
                ));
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
                inline_to_span(child, attrs, link_color, metrics, source_base, spans, link_urls);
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
// Rectangle renderer — for underlines and other solid colour rects
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct RectVertex {
    position: [f32; 2],
    color: [f32; 4],
    uv: [f32; 2],
    rect_size: [f32; 2],
    corner_radius: f32,
}

struct ColoredRect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    color: [f32; 4],
    corner_radius: f32,
}

struct RectRenderer {
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: wgpu::Buffer,
    capacity: usize,
}

impl RectRenderer {
    const INITIAL_CAPACITY: usize = 512;

    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rect_shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "rect.wgsl"
            ))),
        });

        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("rect_pipeline_layout"),
                bind_group_layouts: &[],
                push_constant_ranges: &[],
            });

        let pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("rect_pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<RectVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x2,
                            1 => Float32x4,
                            2 => Float32x2,
                            3 => Float32x2,
                            4 => Float32,
                        ],
                    }],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });

        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rect_vertex_buffer"),
            size: (Self::INITIAL_CAPACITY * 6 * std::mem::size_of::<RectVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            pipeline,
            vertex_buffer,
            capacity: Self::INITIAL_CAPACITY,
        }
    }

    fn draw<'a>(
        &'a mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pass: &mut wgpu::RenderPass<'a>,
        rects: &[ColoredRect],
        viewport_width: f32,
        viewport_height: f32,
    ) {
        if rects.is_empty() {
            return;
        }

        let mut vertices: Vec<RectVertex> = Vec::with_capacity(rects.len() * 6);
        for rect in rects {
            // Convert pixel coords to NDC: x in [0, width] → [-1, 1], y in [0, height] → [1, -1]
            let x0 = rect.x / viewport_width * 2.0 - 1.0;
            let x1 = (rect.x + rect.width) / viewport_width * 2.0 - 1.0;
            let y0 = 1.0 - rect.y / viewport_height * 2.0;
            let y1 = 1.0 - (rect.y + rect.height) / viewport_height * 2.0;
            let c = rect.color;
            let rs = [rect.width, rect.height];
            let cr = rect.corner_radius;
            // Two triangles per rect; uv spans 0..1 over the quad
            vertices.push(RectVertex { position: [x0, y0], color: c, uv: [0.0, 0.0], rect_size: rs, corner_radius: cr });
            vertices.push(RectVertex { position: [x1, y0], color: c, uv: [1.0, 0.0], rect_size: rs, corner_radius: cr });
            vertices.push(RectVertex { position: [x0, y1], color: c, uv: [0.0, 1.0], rect_size: rs, corner_radius: cr });
            vertices.push(RectVertex { position: [x0, y1], color: c, uv: [0.0, 1.0], rect_size: rs, corner_radius: cr });
            vertices.push(RectVertex { position: [x1, y0], color: c, uv: [1.0, 0.0], rect_size: rs, corner_radius: cr });
            vertices.push(RectVertex { position: [x1, y1], color: c, uv: [1.0, 1.0], rect_size: rs, corner_radius: cr });
        }

        // Grow buffer if needed
        let required = vertices.len();
        if required > self.capacity * 6 {
            self.capacity = required / 6 + 64;
            self.vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rect_vertex_buffer"),
                size: (self.capacity * 6 * std::mem::size_of::<RectVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }

        queue.write_buffer(
            &self.vertex_buffer,
            0,
            bytemuck::cast_slice(&vertices),
        );

        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.draw(0..vertices.len() as u32, 0..1);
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
    status_url_buffer: glyphon::Buffer,
    status_info_buffer: glyphon::Buffer,
    nav_back_buffer: glyphon::Buffer,
    nav_forward_buffer: glyphon::Buffer,
    wallets_button_buffer: glyphon::Buffer,
    protocol_selector_buffer: glyphon::Buffer,
    rect_renderer: RectRenderer,
}

// ---------------------------------------------------------------------------
// App — winit ApplicationHandler
// ---------------------------------------------------------------------------

struct NavigationResult {
    uri: String,
    document: Document,
}

// Navigation history and NavButton are in crate::userland.

struct ScrollAnimation {
    start: std::time::Instant,
    from: f32,
    to: f32,
}

impl ScrollAnimation {
    fn new(from: f32, to: f32) -> Self {
        Self {
            start: std::time::Instant::now(),
            from,
            to,
        }
    }

    /// Returns the interpolated scroll offset, or `None` if the animation is
    /// complete (the caller should snap to `self.to` and drop the animation).
    fn tick(&self) -> Option<f32> {
        let elapsed = self.start.elapsed().as_secs_f32();
        if elapsed >= SCROLL_ANIM_DURATION {
            return None;
        }
        let t = elapsed / SCROLL_ANIM_DURATION;
        // Cubic ease-out: 1 - (1-t)^3  —  fast start, gentle deceleration.
        let ease = 1.0 - (1.0 - t).powi(3);
        Some(self.from + (self.to - self.from) * ease)
    }
}

pub(crate) struct App {
    content: ViewContent,
    render: Option<RenderState>,
    a11y_adapter: Option<A11yAdapter>,
    a11y_proxy: Option<EventLoopProxy<accesskit_winit::Event>>,
    scroll_offset: f32,
    colour_mode: ColourMode,
    modifiers: ModifiersState,
    /// Index into `DocumentLayout::heading_indices` for the focused heading.
    focused_heading: Option<usize>,
    font_scale: f32,
    dpi_scale: f32,
    /// Current mouse position in physical pixels.
    cursor_pos: (f32, f32),
    /// Channel for receiving navigation results from async fetches.
    nav_sender: std::sync::mpsc::Sender<NavigationResult>,
    nav_receiver: std::sync::mpsc::Receiver<NavigationResult>,
    /// Active scroll animation (spacebar page-scroll).
    scroll_anim: Option<ScrollAnimation>,
    /// Userland layer — status bar, URL input, navigation, protocol selection.
    userland: UserlandState,
}

impl App {
    pub(crate) fn new(content: ViewContent, uri: String) -> Self {
        let (nav_sender, nav_receiver) = std::sync::mpsc::channel();
        let userland = UserlandState::new(uri);
        Self {
            content,
            render: None,
            a11y_adapter: None,
            a11y_proxy: None,
            scroll_offset: 0.0,
            colour_mode: ColourMode::Light,
            modifiers: ModifiersState::empty(),
            focused_heading: None,
            font_scale: SCALE_DEFAULT,
            dpi_scale: 1.0,
            cursor_pos: (0.0, 0.0),
            nav_sender,
            nav_receiver,
            scroll_anim: None,
            userland,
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
        let d = self.dpi_scale;
        let status_h = self.userland.status_bar_height * d + STATUS_BAR_GUTTER * d;
        let viewport_h = render.config.height as f32 - status_h;
        let max = (render.layout.total_height - viewport_h).max(0.0);
        self.scroll_offset = self.scroll_offset.clamp(0.0, max);
    }

    fn colour_mode_name(&self) -> &str {
        match self.colour_mode {
            ColourMode::Light => "Light",
            ColourMode::Dark => "Dark",
            ColourMode::HighContrast => "High Contrast",
        }
    }

    fn rebuild_status_bar(&mut self) {
        let doc_status = self
            .content
            .document
            .as_ref()
            .map(|d| d.status.to_string());
        let url_text = self.userland.status_url_text();
        let info_text = self.userland.status_info_text(
            self.colour_mode_name(),
            self.font_scale,
            doc_status.as_deref(),
        );
        let scheme_text = self.userland.current_scheme().to_string();
        let d = self.dpi_scale;
        let Some(render) = &mut self.render else { return };
        let margin_left = MARGIN_LEFT * d;
        let margin_right = MARGIN_RIGHT * d;
        let total_width = render.config.width as f32 - margin_left - margin_right;
        let url_width = total_width * 0.6;
        let info_width = total_width * 0.4;

        // Update metrics so DPI changes are reflected.
        let metrics = status_bar_metrics(d);
        render
            .status_url_buffer
            .set_metrics(&mut render.font_system, metrics);
        render
            .status_info_buffer
            .set_metrics(&mut render.font_system, metrics);

        render.status_url_buffer.set_text(
            &mut render.font_system,
            &url_text,
            glyphon::Attrs::new().family(glyphon::Family::SansSerif),
            glyphon::Shaping::Advanced,
        );
        render
            .status_url_buffer
            .set_size(&mut render.font_system, Some(url_width), None);
        render
            .status_url_buffer
            .shape_until_scroll(&mut render.font_system, false);

        render.status_info_buffer.set_text(
            &mut render.font_system,
            &info_text,
            glyphon::Attrs::new().family(glyphon::Family::SansSerif),
            glyphon::Shaping::Advanced,
        );
        render
            .status_info_buffer
            .set_size(&mut render.font_system, Some(info_width), None);
        render
            .status_info_buffer
            .shape_until_scroll(&mut render.font_system, false);

        // Rebuild icon buffers at current DPI.
        let nav_icon_attrs = glyphon::Attrs::new()
            .family(glyphon::Family::Name("phosphor-light"))
            .style(glyphon::Style::Normal)
            .weight(glyphon::Weight::NORMAL);
        let nav_btn_w = NAV_BUTTON_SIZE * d;
        let wallets_btn_w = WALLETS_BUTTON_SIZE * d;

        render
            .nav_back_buffer
            .set_metrics(&mut render.font_system, metrics);
        render.nav_back_buffer.set_text(
            &mut render.font_system,
            &crate::icons::ARROW_LEFT.to_string(),
            nav_icon_attrs,
            glyphon::Shaping::Advanced,
        );
        render
            .nav_back_buffer
            .set_size(&mut render.font_system, Some(nav_btn_w), None);
        render
            .nav_back_buffer
            .shape_until_scroll(&mut render.font_system, false);

        render
            .nav_forward_buffer
            .set_metrics(&mut render.font_system, metrics);
        render.nav_forward_buffer.set_text(
            &mut render.font_system,
            &crate::icons::ARROW_RIGHT.to_string(),
            nav_icon_attrs,
            glyphon::Shaping::Advanced,
        );
        render
            .nav_forward_buffer
            .set_size(&mut render.font_system, Some(nav_btn_w), None);
        render
            .nav_forward_buffer
            .shape_until_scroll(&mut render.font_system, false);

        render
            .wallets_button_buffer
            .set_metrics(&mut render.font_system, metrics);
        render.wallets_button_buffer.set_text(
            &mut render.font_system,
            &crate::icons::LIST.to_string(),
            nav_icon_attrs,
            glyphon::Shaping::Advanced,
        );
        render
            .wallets_button_buffer
            .set_size(&mut render.font_system, Some(wallets_btn_w), None);
        render
            .wallets_button_buffer
            .shape_until_scroll(&mut render.font_system, false);

        // Protocol selector pill
        render
            .protocol_selector_buffer
            .set_metrics(&mut render.font_system, metrics);
        render.protocol_selector_buffer.set_text(
            &mut render.font_system,
            &scheme_text,
            glyphon::Attrs::new().family(glyphon::Family::SansSerif),
            glyphon::Shaping::Advanced,
        );
        render
            .protocol_selector_buffer
            .set_size(&mut render.font_system, Some(url_width), None);
        render
            .protocol_selector_buffer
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
                self.dpi_scale,
                self.userland.source_base(),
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

    /// Hit-test the current cursor position against link spans.
    /// Returns the URL of the link under the cursor, if any.
    fn hit_test_link(&self) -> Option<&str> {
        let Some(render) = &self.render else {
            return None;
        };
        let (cx, cy) = self.cursor_pos;
        let d = self.dpi_scale;
        let content_bottom =
            render.config.height as f32 - self.userland.status_bar_height * d - STATUS_BAR_GUTTER * d;

        // Ignore cursor in status bar area.
        if cy >= content_bottom {
            return None;
        }

        let doc_y = cy + self.scroll_offset;

        for block in &render.layout.blocks {
            // Quick bounds check on the block.
            let block_top = block.y;
            let block_bottom = block.y + block.height;
            if doc_y < block_top || doc_y > block_bottom {
                continue;
            }
            // x must be within the block's horizontal extent.
            // Content width is implied by the buffer; use a generous check.
            if cx < block.x {
                continue;
            }

            // Check link spans within this block.
            let local_y = doc_y - block.y;
            let local_x = cx - block.x;
            for link in &block.links {
                for rect in &link.rects {
                    // The rect.y is relative to block top, at the underline position.
                    // The clickable area extends from the line top to the underline.
                    // Approximate the line top as rect.y minus line_height.
                    // A simpler approach: use a generous vertical band around the rect.
                    let line_height_approx = 28.0 * self.dpi_scale;
                    let rect_top = (rect.y - line_height_approx).max(0.0);
                    let rect_bottom = rect.y + 2.0;
                    if local_x >= rect.x
                        && local_x <= rect.x + rect.width
                        && local_y >= rect_top
                        && local_y <= rect_bottom
                    {
                        return Some(&link.url);
                    }
                }
            }
        }
        None
    }

    /// Hit-test the current cursor position against back/forward nav buttons.
    fn hit_test_nav_button(&self) -> Option<NavButton> {
        let Some(render) = &self.render else {
            return None;
        };
        let (cx, cy) = self.cursor_pos;
        let d = self.dpi_scale;
        let gutter = STATUS_BAR_GUTTER * d;
        let inset = STATUS_BAR_INSET * d;
        let status_h = self.userland.status_bar_height * d;
        let viewport_h = render.config.height as f32;
        let bar_y = viewport_h - status_h - gutter;

        // Cursor must be in the status bar area.
        if cy < bar_y || cy > bar_y + status_h {
            return None;
        }

        let bar_content_left = gutter + inset;
        let btn_w = NAV_BUTTON_SIZE * d;
        let btn_gap = NAV_BUTTON_GAP * d;

        // Back button rect
        let back_right = bar_content_left + btn_w;
        if cx >= bar_content_left && cx < back_right {
            return Some(NavButton::Back);
        }

        // Forward button rect
        let fwd_left = bar_content_left + btn_w + btn_gap;
        let fwd_right = fwd_left + btn_w;
        if cx >= fwd_left && cx < fwd_right {
            return Some(NavButton::Forward);
        }

        None
    }

    /// Hit-test the current cursor position against the protocol selector pill.
    fn hit_test_protocol_selector(&self) -> bool {
        let Some(render) = &self.render else {
            return false;
        };
        let (cx, cy) = self.cursor_pos;
        let d = self.dpi_scale;
        let gutter = STATUS_BAR_GUTTER * d;
        let inset = STATUS_BAR_INSET * d;
        let status_h = self.userland.status_bar_height * d;
        let status_padding = STATUS_BAR_PADDING * d;
        let viewport_h = render.config.height as f32;
        let bar_y = viewport_h - status_h - gutter;

        if cy < bar_y || cy > bar_y + status_h {
            return false;
        }

        let bar_content_left = gutter + inset;
        let btn_w = NAV_BUTTON_SIZE * d;
        let btn_gap = NAV_BUTTON_GAP * d;
        let nav_offset = (btn_w * 2.0) + (btn_gap * 2.0);

        let selector_text_w = render
            .protocol_selector_buffer
            .layout_runs()
            .map(|r| r.line_w)
            .fold(0.0f32, f32::max);
        let selector_pad = PROTOCOL_SELECTOR_PAD_H * d;
        let selector_pill_w = selector_text_w + selector_pad * 2.0;
        let selector_x = bar_content_left + nav_offset;
        let single_h = STATUS_BAR_HEIGHT_SINGLE * d;
        let selector_pill_h = single_h - status_padding * 2.0;
        let selector_pill_y = bar_y + status_padding;

        cx >= selector_x
            && cx < selector_x + selector_pill_w
            && cy >= selector_pill_y
            && cy < selector_pill_y + selector_pill_h
    }

    /// Hit-test the URL text area (between protocol pill and info text).
    fn hit_test_url_area(&self) -> bool {
        let Some(render) = &self.render else {
            return false;
        };
        let (cx, cy) = self.cursor_pos;
        let d = self.dpi_scale;
        let gutter = STATUS_BAR_GUTTER * d;
        let inset = STATUS_BAR_INSET * d;
        let status_h = self.userland.status_bar_height * d;
        let viewport_h = render.config.height as f32;
        let bar_y = viewport_h - status_h - gutter;

        if cy < bar_y || cy > bar_y + status_h {
            return false;
        }

        let bar_content_left = gutter + inset;
        let btn_w = NAV_BUTTON_SIZE * d;
        let btn_gap = NAV_BUTTON_GAP * d;
        let nav_offset = (btn_w * 2.0) + (btn_gap * 2.0);

        let selector_text_w = render
            .protocol_selector_buffer
            .layout_runs()
            .map(|r| r.line_w)
            .fold(0.0f32, f32::max);
        let selector_pad = PROTOCOL_SELECTOR_PAD_H * d;
        let selector_pill_w = selector_text_w + selector_pad * 2.0;
        let selector_gap = PROTOCOL_SELECTOR_GAP * d;
        let url_left = bar_content_left + nav_offset + selector_pill_w + selector_gap;

        let wallets_size = WALLETS_BUTTON_SIZE * d;
        let bar_w = viewport_h - gutter * 2.0; // approximate; exact not critical
        let wallets_circle_x = gutter + bar_w - inset - wallets_size;
        let info_right_edge = wallets_circle_x - inset;

        cx >= url_left && cx < info_right_edge
    }

    /// Hit-test the dropup menu. Returns the item index if hovered.
    fn hit_test_dropup(&self) -> Option<usize> {
        if !self.userland.dropup.open {
            return None;
        }
        let Some(render) = &self.render else {
            return None;
        };
        let (cx, cy) = self.cursor_pos;
        let d = self.dpi_scale;
        let gutter = STATUS_BAR_GUTTER * d;
        let inset = STATUS_BAR_INSET * d;
        let status_h = self.userland.status_bar_height * d;
        let viewport_h = render.config.height as f32;
        let bar_y = viewport_h - status_h - gutter;

        let bar_content_left = gutter + inset;
        let btn_w = NAV_BUTTON_SIZE * d;
        let btn_gap = NAV_BUTTON_GAP * d;
        let nav_offset = (btn_w * 2.0) + (btn_gap * 2.0);
        let selector_x = bar_content_left + nav_offset;

        let item_h = DROPUP_ITEM_HEIGHT * d;
        let pad = DROPUP_PADDING * d;
        let num_items = REGISTERED_SCHEMES.len();
        let menu_h = item_h * num_items as f32 + pad * 2.0;
        let menu_y = bar_y - menu_h - 4.0 * d;
        let menu_w = 140.0 * d;

        if cx < selector_x || cx > selector_x + menu_w {
            return None;
        }
        if cy < menu_y || cy > menu_y + menu_h {
            return None;
        }

        let local_y = cy - menu_y - pad;
        if local_y < 0.0 {
            return None;
        }
        let idx = (local_y / item_h) as usize;
        if idx < num_items {
            Some(idx)
        } else {
            None
        }
    }

    /// Switch to a named protocol scheme: save per-protocol text, animate bar
    /// height, and navigate.
    fn switch_to_protocol(&mut self, scheme: &str) {
        let new_url = self.userland.prepare_switch_protocol(scheme);
        self.navigate_internal(new_url); // updates self.userland.uri
        self.userland.animate_bar_height_if_needed(); // now sees the new scheme
    }

    fn navigate(&mut self, url: String) {
        let scheme = url.split("://").next().unwrap_or("");
        match scheme {
            "hello" | "https" | "http" | "claude" | "openai" => {
                self.navigate_internal(url);
            }
            _ => {
                let _ = std::process::Command::new("open").arg(&url).spawn();
            }
        }
    }

    fn navigate_internal(&mut self, url: String) {
        if let Some(doc) = &self.content.document {
            self.userland.push_history(doc, self.scroll_offset);
        }
        let tx = self.nav_sender.clone();
        self.userland.uri = url.clone();
        self.userland.is_loading = true;
        self.userland.load_start = std::time::Instant::now();
        self.rebuild_status_bar();
        if let Some(r) = &self.render {
            r.window.request_redraw();
        }

        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().expect("failed to create tokio runtime");
            rt.block_on(async {
                if let Ok(protocol) = crate::protocols::resolve(&url).await {
                    let mut capture = ViewContent::new();
                    protocol.build(&mut capture);
                    if let Some(document) = capture.document {
                        let _ = tx.send(NavigationResult {
                            uri: url,
                            document,
                        });
                    }
                }
            });
        });
    }

    fn navigate_back(&mut self) {
        if self.userland.is_loading || !self.userland.can_go_back() {
            return;
        }
        let doc = match &self.content.document {
            Some(doc) => doc,
            None => return,
        };
        let entry = match self.userland.go_back(doc, self.scroll_offset) {
            Some(e) => e,
            None => return,
        };
        self.userland.uri = entry.uri;
        self.content.document = Some(entry.document);
        self.scroll_offset = entry.scroll_offset;
        self.focused_heading = None;
        self.userland.animate_bar_height_if_needed();
        self.rebuild_layout();
        self.clamp_scroll();
        self.rebuild_status_bar();
        if let Some(r) = &self.render {
            r.window.request_redraw();
        }
    }

    fn navigate_forward(&mut self) {
        if self.userland.is_loading || !self.userland.can_go_forward() {
            return;
        }
        let doc = match &self.content.document {
            Some(doc) => doc,
            None => return,
        };
        let entry = match self.userland.go_forward(doc, self.scroll_offset) {
            Some(e) => e,
            None => return,
        };
        self.userland.uri = entry.uri;
        self.content.document = Some(entry.document);
        self.scroll_offset = entry.scroll_offset;
        self.focused_heading = None;
        self.userland.animate_bar_height_if_needed();
        self.rebuild_layout();
        self.clamp_scroll();
        self.rebuild_status_bar();
        if let Some(r) = &self.render {
            r.window.request_redraw();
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
                        .with_titlebar_transparent(true)
                        .with_title_hidden(true)
                        .with_fullsize_content_view(true)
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

        // DPI scale
        self.dpi_scale = window.scale_factor() as f32;

        // Text rendering setup
        let mut font_system = glyphon::FontSystem::new();
        font_system.db_mut().load_font_data(ET_BOOK_ROMAN.to_vec());
        font_system.db_mut().load_font_data(ET_BOOK_BOLD.to_vec());
        font_system.db_mut().load_font_data(ET_BOOK_ITALIC.to_vec());
        font_system.db_mut().load_font_data(PHOSPHOR_LIGHT.to_vec());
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

        // Rectangle renderer (for underlines)
        let rect_renderer = RectRenderer::new(&device, config.format);

        // Build document layout
        let palette = self.colour_mode.palette();
        let layout = if let Some(doc) = &self.content.document {
            DocumentLayout::build(
                doc,
                &mut font_system,
                config.width as f32,
                &palette,
                self.font_scale,
                self.dpi_scale,
                self.userland.source_base(),
            )
        } else {
            DocumentLayout::new()
        };

        // Status bar — split into URL (left) and info (right)
        let d = self.dpi_scale;
        let doc_status = self.content.document.as_ref().map(|d| d.status.to_string());
        let url_text = self.userland.status_url_text();
        let info_text = self.userland.status_info_text(
            self.colour_mode_name(),
            self.font_scale,
            doc_status.as_deref(),
        );
        let margin_left = MARGIN_LEFT * d;
        let margin_right = MARGIN_RIGHT * d;
        let total_width = config.width as f32 - margin_left - margin_right;
        let url_width = total_width * 0.6;
        let info_width = total_width * 0.4;
        let status_metrics = status_bar_metrics(d);
        let status_url_buffer = make_text_buffer(
            &mut font_system,
            &url_text,
            status_metrics,
            url_width,
            glyphon::Attrs::new().family(glyphon::Family::SansSerif),
        );
        let status_info_buffer = make_text_buffer(
            &mut font_system,
            &info_text,
            status_metrics,
            info_width,
            glyphon::Attrs::new().family(glyphon::Family::SansSerif),
        );

        // Navigation back/forward icon buffers (1.12)
        let nav_icon_attrs = glyphon::Attrs::new()
            .family(glyphon::Family::Name("phosphor-light"))
            .style(glyphon::Style::Normal)
            .weight(glyphon::Weight::NORMAL);
        let nav_button_width = NAV_BUTTON_SIZE * d;
        let nav_back_buffer = make_text_buffer(
            &mut font_system,
            &crate::icons::ARROW_LEFT.to_string(),
            status_metrics,
            nav_button_width,
            nav_icon_attrs,
        );
        let nav_forward_buffer = make_text_buffer(
            &mut font_system,
            &crate::icons::ARROW_RIGHT.to_string(),
            status_metrics,
            nav_button_width,
            nav_icon_attrs,
        );

        // Wallets button icon (circle at right of status bar)
        let wallets_btn_size = WALLETS_BUTTON_SIZE * d;
        let wallets_button_buffer = make_text_buffer(
            &mut font_system,
            &crate::icons::LIST.to_string(),
            status_metrics,
            wallets_btn_size,
            nav_icon_attrs,
        );

        // Protocol selector pill
        let scheme_text = self.userland.current_scheme();
        let selector_width = url_width; // will be sized by rebuild_status_bar
        let protocol_selector_buffer = make_text_buffer(
            &mut font_system,
            scheme_text,
            status_metrics,
            selector_width,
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
            status_url_buffer,
            status_info_buffer,
            nav_back_buffer,
            nav_forward_buffer,
            wallets_button_buffer,
            protocol_selector_buffer,
            rect_renderer,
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
                            let margin_top = MARGIN_TOP * self.dpi_scale;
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
                                                        (block.y - margin_top).max(0.0);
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
                            let margin_top = MARGIN_TOP * self.dpi_scale;
                            let mut next_id = 1u64;
                            for (i, block) in doc.blocks.iter().enumerate() {
                                let bid = next_id;
                                next_id += 1;
                                if accesskit::NodeId(bid) == req.target {
                                    if let Some(render) = &self.render {
                                        if let Some(lb) = render.layout.blocks.get(i)
                                        {
                                            self.scroll_offset =
                                                (lb.y - margin_top).max(0.0);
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
                        self.scroll_offset += SCROLL_STEP * self.dpi_scale;
                        self.clamp_scroll();
                        if let Some(r) = &self.render {
                            r.window.request_redraw();
                        }
                    }
                    accesskit::Action::ScrollUp => {
                        self.scroll_offset -= SCROLL_STEP * self.dpi_scale;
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

        // Handle cursor/click events before taking the long-lived mutable
        // borrow of self.render, since hit_test_link borrows self immutably.
        match &event {
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_pos = (position.x as f32, position.y as f32);

                // Dropup hover tracking
                if self.userland.dropup.open {
                    let old = self.userland.dropup.hovered_index;
                    self.userland.dropup.hovered_index = self.hit_test_dropup();
                    if old != self.userland.dropup.hovered_index {
                        if let Some(r) = &self.render {
                            r.window.request_redraw();
                        }
                    }
                }

                // Nav button hover tracking
                let old_hover = self.userland.nav_button_hover;
                self.userland.nav_button_hover = self.hit_test_nav_button();

                // Clear pressed state if cursor moves off the pressed button.
                if let Some(pressed) = self.userland.nav_button_pressed {
                    if self.userland.nav_button_hover != Some(pressed) {
                        self.userland.nav_button_pressed = None;
                    }
                }

                let over_nav = match self.userland.nav_button_hover {
                    Some(NavButton::Back) => self.userland.can_go_back(),
                    Some(NavButton::Forward) => self.userland.can_go_forward(),
                    None => false,
                };
                let over_selector = self.hit_test_protocol_selector();
                let over_url = self.hit_test_url_area();
                let over_link = self.hit_test_link().is_some();
                let cursor = if over_url {
                    winit::window::CursorIcon::Text
                } else if over_nav || over_selector || over_link {
                    winit::window::CursorIcon::Pointer
                } else {
                    winit::window::CursorIcon::Default
                };
                if let Some(r) = &self.render {
                    r.window.set_cursor(cursor);
                    if old_hover != self.userland.nav_button_hover {
                        r.window.request_redraw();
                    }
                }
                return;
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: winit::event::MouseButton::Left,
                ..
            } => {
                // Dropup takes priority when open.
                if self.userland.dropup.open {
                    if let Some(idx) = self.hit_test_dropup() {
                        if let Some(scheme) = self.userland.dropup_scheme(idx) {
                            let scheme = scheme.to_string();
                            self.userland.close_dropup();
                            self.switch_to_protocol(&scheme);
                        }
                    } else {
                        self.userland.close_dropup();
                        if let Some(r) = &self.render {
                            r.window.request_redraw();
                        }
                    }
                    return;
                }

                // Nav buttons take priority over link hit-test.
                match self.hit_test_nav_button() {
                    Some(NavButton::Back) if self.userland.can_go_back() => {
                        self.userland.nav_button_pressed = Some(NavButton::Back);
                        self.navigate_back();
                        return;
                    }
                    Some(NavButton::Forward) if self.userland.can_go_forward() => {
                        self.userland.nav_button_pressed = Some(NavButton::Forward);
                        self.navigate_forward();
                        return;
                    }
                    _ => {}
                }
                if self.hit_test_protocol_selector() {
                    self.userland.open_dropup();
                    if let Some(r) = &self.render {
                        r.window.request_redraw();
                    }
                    return;
                }
                if self.hit_test_url_area() {
                    self.userland.focus_input();
                    self.rebuild_status_bar();
                    if let Some(r) = &self.render {
                        r.window.request_redraw();
                    }
                    return;
                }
                // Click outside URL area while focused → cancel.
                if self.userland.input.focus == InputFocus::Focused {
                    self.userland.unfocus_input(false);
                    self.rebuild_status_bar();
                    if let Some(r) = &self.render {
                        r.window.request_redraw();
                    }
                    return;
                }
                if let Some(url) = self.hit_test_link().map(|s| s.to_string()) {
                    self.navigate(url);
                }
                return;
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: winit::event::MouseButton::Left,
                ..
            } => {
                if self.userland.nav_button_pressed.is_some() {
                    self.userland.nav_button_pressed = None;
                    if let Some(r) = &self.render {
                        r.window.request_redraw();
                    }
                }
                return;
            }
            _ => {}
        }

        let Some(render) = &mut self.render else {
            return;
        };

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),

            WindowEvent::ModifiersChanged(new_modifiers) => {
                self.modifiers = new_modifiers.state();
            }

            WindowEvent::ScaleFactorChanged { .. } => {
                // dpi_scale is NOT updated here.
                // Resized fires next and detects the mismatch → rebuild_layout.
            }

            WindowEvent::Resized(new_size) => {
                render.config.width = new_size.width.max(1);
                render.config.height = new_size.height.max(1);
                render.surface.configure(&render.device, &render.config);
                // Full rebuild on DPI change to re-shape at new scale;
                // otherwise just reflow (fast line-breaking only).
                let new_dpi = render.window.scale_factor() as f32;
                if (new_dpi - self.dpi_scale).abs() > f32::EPSILON {
                    self.dpi_scale = new_dpi;
                    self.rebuild_layout();
                } else {
                    render.layout.reflow(
                        &mut render.font_system,
                        render.config.width as f32,
                        self.dpi_scale,
                    );
                    self.rebuild_status_bar();
                }
                self.clamp_scroll();
                if let Some(r) = &self.render {
                    r.window.request_redraw();
                }
            }

            WindowEvent::MouseWheel { delta, .. } => {
                self.scroll_anim = None; // cancel animated scroll
                let scroll_step = SCROLL_STEP * self.dpi_scale;
                match delta {
                    MouseScrollDelta::LineDelta(_, y) => {
                        self.scroll_offset -= y * scroll_step;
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
                    let status_h = self.userland.status_bar_height * self.dpi_scale
                        + STATUS_BAR_GUTTER * self.dpi_scale;
                    let viewport_h = render.config.height as f32 - status_h;
                    let scroll_step = SCROLL_STEP * self.dpi_scale;

                    // Escape closes dropup first.
                    if key_ev.logical_key == Key::Named(NamedKey::Escape)
                        && self.userland.dropup.open
                    {
                        self.userland.close_dropup();
                        if let Some(r) = &self.render {
                            r.window.request_redraw();
                        }
                        return;
                    }

                    // When input is focused, intercept all keys.
                    if self.userland.input.focus == InputFocus::Focused {
                        match key_ev.logical_key {
                            Key::Named(NamedKey::Enter) => {
                                if let Some(uri) = self.userland.unfocus_input(true) {
                                    self.navigate_internal(uri);
                                }
                            }
                            Key::Named(NamedKey::Escape) => {
                                self.userland.unfocus_input(false);
                                self.rebuild_status_bar();
                            }
                            Key::Named(NamedKey::Backspace) => {
                                self.userland.input_backspace();
                                self.rebuild_status_bar();
                            }
                            Key::Named(NamedKey::Delete) => {
                                self.userland.input_delete();
                                self.rebuild_status_bar();
                            }
                            Key::Named(NamedKey::ArrowLeft) => {
                                self.userland.input_move_left();
                                self.rebuild_status_bar();
                            }
                            Key::Named(NamedKey::ArrowRight) => {
                                self.userland.input_move_right();
                                self.rebuild_status_bar();
                            }
                            Key::Named(NamedKey::Home) => {
                                self.userland.input_move_home();
                                self.rebuild_status_bar();
                            }
                            Key::Named(NamedKey::End) => {
                                self.userland.input_move_end();
                                self.rebuild_status_bar();
                            }
                            Key::Character(ref c) => {
                                for ch in c.chars() {
                                    if !ch.is_control() {
                                        self.userland.input_insert_char(ch);
                                    }
                                }
                                self.rebuild_status_bar();
                            }
                            _ => {}
                        }
                        if let Some(r) = &self.render {
                            r.window.request_redraw();
                        }
                        return;
                    }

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
                                // Cmd+L — focus URL input
                                "l" => {
                                    self.userland.focus_input();
                                    self.rebuild_status_bar();
                                    if let Some(r) = &self.render {
                                        r.window.request_redraw();
                                    }
                                    return;
                                }
                                // Cmd+[ — navigate back (1.12)
                                "[" => {
                                    self.navigate_back();
                                    return;
                                }
                                // Cmd+] — navigate forward (1.12)
                                "]" => {
                                    self.navigate_forward();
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
                                            let margin_top = MARGIN_TOP * self.dpi_scale;
                                            let target = block.y - margin_top;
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
                            self.scroll_anim = None;
                            self.scroll_offset -= scroll_step;
                        }
                        Key::Named(NamedKey::ArrowDown) => {
                            self.scroll_anim = None;
                            self.scroll_offset += scroll_step;
                        }
                        Key::Named(NamedKey::PageUp) => {
                            let from = self.scroll_offset;
                            let to = (from - viewport_h * SCROLL_PAGE_FACTOR).max(0.0);
                            if (to - from).abs() > 0.5 {
                                self.scroll_anim = Some(ScrollAnimation::new(from, to));
                                if let Some(r) = &self.render {
                                    r.window.request_redraw();
                                }
                            }
                            return;
                        }
                        Key::Named(NamedKey::PageDown) => {
                            let from = self.scroll_offset;
                            let max_scroll =
                                (render.layout.total_height - viewport_h).max(0.0);
                            let to = (from + viewport_h * SCROLL_PAGE_FACTOR)
                                .min(max_scroll);
                            if (to - from).abs() > 0.5 {
                                self.scroll_anim = Some(ScrollAnimation::new(from, to));
                                if let Some(r) = &self.render {
                                    r.window.request_redraw();
                                }
                            }
                            return;
                        }
                        Key::Named(NamedKey::Home) => {
                            self.scroll_anim = None;
                            self.scroll_offset = 0.0;
                        }
                        Key::Named(NamedKey::End) => {
                            self.scroll_anim = None;
                            let max =
                                (render.layout.total_height - viewport_h).max(0.0);
                            self.scroll_offset = max;
                        }
                        Key::Named(NamedKey::Space) => {
                            // Animated page-scroll: compute clamped target,
                            // then let about_to_wait drive the interpolation.
                            let from = self.scroll_offset;
                            let max_scroll =
                                (render.layout.total_height - viewport_h).max(0.0);
                            let to = (from + viewport_h * SCROLL_PAGE_FACTOR)
                                .min(max_scroll);
                            if (to - from).abs() > 0.5 {
                                self.scroll_anim = Some(ScrollAnimation::new(from, to));
                                if let Some(r) = &self.render {
                                    r.window.request_redraw();
                                }
                            }
                            return;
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
                let d = self.dpi_scale;
                let status_h = self.userland.status_bar_height * d;
                let margin_left = MARGIN_LEFT * d;
                let margin_right = MARGIN_RIGHT * d;
                let max_width = MAX_CONTENT_WIDTH * d;
                let status_padding = STATUS_BAR_PADDING * d;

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

                // Collect visible text areas — document blocks start at y=0,
                // status bar is at the bottom.
                let viewport_w = render.config.width as f32;
                let viewport_h = render.config.height as f32;
                let content_bottom = viewport_h - status_h - STATUS_BAR_GUTTER * d;
                let mut visible: Vec<glyphon::TextArea> = render
                    .layout
                    .blocks
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| {
                        let top = b.y - self.scroll_offset;
                        let bottom = top + b.height;
                        bottom > 0.0 && top < content_bottom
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
                            top: b.y - self.scroll_offset,
                            scale: 1.0,
                            bounds: glyphon::TextBounds {
                                left: 0,
                                top: 0,
                                right: render.config.width as i32,
                                bottom: content_bottom as i32,
                            },
                            default_color: color,
                            custom_glyphs: &[],
                        }
                    })
                    .collect();

                // Collect underline and separator rects for visible blocks
                let link_rgba = [
                    palette.link.r() as f32 / 255.0,
                    palette.link.g() as f32 / 255.0,
                    palette.link.b() as f32 / 255.0,
                    palette.link.a() as f32 / 255.0,
                ];
                let sep_rgba = [
                    palette.separator.r() as f32 / 255.0,
                    palette.separator.g() as f32 / 255.0,
                    palette.separator.b() as f32 / 255.0,
                    palette.separator.a() as f32 / 255.0,
                ];
                let content_width =
                    (viewport_w - margin_left - margin_right).min(max_width);
                let mut underline_rects: Vec<ColoredRect> = Vec::new();
                for b in render.layout.blocks.iter() {
                    let block_top = b.y - self.scroll_offset;
                    let block_bottom = block_top + b.height;
                    if block_bottom <= 0.0 || block_top >= content_bottom {
                        continue;
                    }
                    // Code block separator lines (top and bottom)
                    if b.has_separators {
                        let pad = CODE_BLOCK_PADDING * d;
                        let line_h = 1.0 * d;
                        let line_x = b.x - pad;
                        // Top line
                        underline_rects.push(ColoredRect {
                            x: line_x,
                            y: block_top - pad,
                            width: content_width,
                            height: line_h,
                            color: sep_rgba,
                            corner_radius: 0.0,
                        });
                        // Bottom line
                        underline_rects.push(ColoredRect {
                            x: line_x,
                            y: block_top + b.height + pad - line_h,
                            width: content_width,
                            height: line_h,
                            color: sep_rgba,
                            corner_radius: 0.0,
                        });
                    }
                    for u in &b.underlines {
                        let uy = block_top + u.y;
                        if uy >= 0.0 && uy < content_bottom {
                            underline_rects.push(ColoredRect {
                                x: b.x + u.x,
                                y: uy,
                                width: u.width,
                                height: 1.0 * d,
                                color: link_rgba,
                                corner_radius: 0.0,
                            });
                        }
                    }
                }

                // Status bar — rounded background with gutter + inset padding.
                let gutter = STATUS_BAR_GUTTER * d;
                let inset = STATUS_BAR_INSET * d;
                let bar_x = gutter;
                let bar_y = viewport_h - status_h - gutter;
                let bar_w = viewport_w - gutter * 2.0;
                let bar_h = status_h;
                let single_h = STATUS_BAR_HEIGHT_SINGLE * d;
                let bar_radius = single_h / 2.0; // fixed radius from single-line height

                // 10% opaque foreground as background tint
                let fg = palette.foreground;
                let bar_bg_rgba = [
                    fg.r() as f32 / 255.0,
                    fg.g() as f32 / 255.0,
                    fg.b() as f32 / 255.0,
                    0.10,
                ];
                underline_rects.push(ColoredRect {
                    x: bar_x,
                    y: bar_y,
                    width: bar_w,
                    height: bar_h,
                    color: bar_bg_rgba,
                    corner_radius: bar_radius,
                });

                // Wallets circle button — top-right of the bar
                let wallets_size = WALLETS_BUTTON_SIZE * d;
                let wallets_circle_x = bar_x + bar_w - inset - wallets_size;
                let wallets_circle_y = bar_y + (single_h - wallets_size) / 2.0;
                underline_rects.push(ColoredRect {
                    x: wallets_circle_x,
                    y: wallets_circle_y,
                    width: wallets_size,
                    height: wallets_size,
                    color: bar_bg_rgba,
                    corner_radius: wallets_size / 2.0,
                });

                // Text vertical centre within the bar
                let status_top = bar_y + status_padding;
                let status_bounds = glyphon::TextBounds {
                    left: 0,
                    top: bar_y as i32,
                    right: render.config.width as i32,
                    bottom: (bar_y + bar_h) as i32,
                };

                // Left edge of content inside the rounded bar
                let bar_content_left = bar_x + inset;

                // Navigation back/forward buttons (1.12)
                let nav_btn_w = NAV_BUTTON_SIZE * d;
                let nav_btn_gap = NAV_BUTTON_GAP * d;
                let nav_offset = (nav_btn_w * 2.0) + (nav_btn_gap * 2.0);

                let back_color = match (
                    self.userland.can_go_back(),
                    self.userland.nav_button_pressed,
                    self.userland.nav_button_hover,
                ) {
                    (false, _, _) => palette.separator,
                    (_, Some(NavButton::Back), _) => palette.focus,
                    (_, _, Some(NavButton::Back)) => palette.foreground,
                    _ => palette.subdued,
                };
                visible.push(glyphon::TextArea {
                    buffer: &render.nav_back_buffer,
                    left: bar_content_left,
                    top: status_top,
                    scale: 1.0,
                    bounds: status_bounds,
                    default_color: back_color,
                    custom_glyphs: &[],
                });

                let forward_color = match (
                    self.userland.can_go_forward(),
                    self.userland.nav_button_pressed,
                    self.userland.nav_button_hover,
                ) {
                    (false, _, _) => palette.separator,
                    (_, Some(NavButton::Forward), _) => palette.focus,
                    (_, _, Some(NavButton::Forward)) => palette.foreground,
                    _ => palette.subdued,
                };
                visible.push(glyphon::TextArea {
                    buffer: &render.nav_forward_buffer,
                    left: bar_content_left + nav_btn_w + nav_btn_gap,
                    top: status_top,
                    scale: 1.0,
                    bounds: status_bounds,
                    default_color: forward_color,
                    custom_glyphs: &[],
                });

                // Protocol selector pill
                let selector_text_w = render
                    .protocol_selector_buffer
                    .layout_runs()
                    .map(|r| r.line_w)
                    .fold(0.0f32, f32::max);
                let selector_pad = PROTOCOL_SELECTOR_PAD_H * d;
                let selector_gap = PROTOCOL_SELECTOR_GAP * d;
                let selector_pill_w = selector_text_w + selector_pad * 2.0;
                let selector_x = bar_content_left + nav_offset;
                let selector_pill_h = single_h - status_padding * 2.0;
                let selector_pill_y = bar_y + status_padding;

                // Pill background
                underline_rects.push(ColoredRect {
                    x: selector_x,
                    y: selector_pill_y,
                    width: selector_pill_w,
                    height: selector_pill_h,
                    color: bar_bg_rgba,
                    corner_radius: selector_pill_h / 2.0,
                });

                // Selector text
                visible.push(glyphon::TextArea {
                    buffer: &render.protocol_selector_buffer,
                    left: selector_x + selector_pad,
                    top: status_top,
                    scale: 1.0,
                    bounds: status_bounds,
                    default_color: palette.foreground,
                    custom_glyphs: &[],
                });

                // URL (left-aligned) — colour depends on state
                let url_left =
                    bar_content_left + nav_offset + selector_pill_w + selector_gap;
                let url_color = if self.userland.input.focus == InputFocus::Focused {
                    palette.foreground
                } else if self.userland.is_loading {
                    palette.focus
                } else {
                    palette.subdued
                };
                visible.push(glyphon::TextArea {
                    buffer: &render.status_url_buffer,
                    left: url_left,
                    top: status_top,
                    scale: 1.0,
                    bounds: status_bounds,
                    default_color: url_color,
                    custom_glyphs: &[],
                });

                // Cursor when input focused
                if self.userland.input.focus == InputFocus::Focused {
                    let elapsed = self.userland.input.cursor_blink_start
                        .elapsed()
                        .as_secs_f32();
                    let blink_on = (elapsed / CURSOR_BLINK_INTERVAL) as u32 % 2 == 0;
                    if blink_on {
                        // Measure text width up to cursor position
                        let cursor_x_offset = measure_text_width_to_offset(
                            &render.status_url_buffer,
                            self.userland.input.cursor,
                        );
                        let cursor_h = single_h - status_padding * 2.0;
                        let cursor_rect_x = url_left + cursor_x_offset;
                        let fg_rgba = [
                            palette.foreground.r() as f32 / 255.0,
                            palette.foreground.g() as f32 / 255.0,
                            palette.foreground.b() as f32 / 255.0,
                            palette.foreground.a() as f32 / 255.0,
                        ];
                        underline_rects.push(ColoredRect {
                            x: cursor_rect_x,
                            y: status_top,
                            width: CURSOR_WIDTH * d,
                            height: cursor_h,
                            color: fg_rgba,
                            corner_radius: 0.0,
                        });
                    }
                }

                // Info (right-aligned) — positioned before the Wallets circle
                let info_text_width = render
                    .status_info_buffer
                    .layout_runs()
                    .map(|r| r.line_w)
                    .fold(0.0f32, f32::max);
                let info_right_edge = wallets_circle_x - inset;
                let info_left = info_right_edge - info_text_width;
                visible.push(glyphon::TextArea {
                    buffer: &render.status_info_buffer,
                    left: info_left,
                    top: status_top,
                    scale: 1.0,
                    bounds: status_bounds,
                    default_color: palette.subdued,
                    custom_glyphs: &[],
                });

                // Wallets icon centred in the circle (both axes)
                let icon_w = render
                    .wallets_button_buffer
                    .layout_runs()
                    .map(|r| r.line_w)
                    .fold(0.0f32, f32::max);
                let icon_h = render
                    .wallets_button_buffer
                    .layout_runs()
                    .last()
                    .map(|r| r.line_top + r.line_height)
                    .unwrap_or(0.0);
                let wallets_icon_left =
                    wallets_circle_x + (wallets_size - icon_w) / 2.0;
                let wallets_icon_top =
                    wallets_circle_y + (wallets_size - icon_h) / 2.0;
                visible.push(glyphon::TextArea {
                    buffer: &render.wallets_button_buffer,
                    left: wallets_icon_left,
                    top: wallets_icon_top,
                    scale: 1.0,
                    bounds: status_bounds,
                    default_color: palette.subdued,
                    custom_glyphs: &[],
                });

                // Dropup menu
                let dropup_buffers: Vec<(glyphon::Buffer, glyphon::Color, f32, f32)>;
                let dropup_menu_bounds: Option<glyphon::TextBounds>;
                if self.userland.dropup.open || self.userland.dropup.anim.is_some() {
                    let progress = self.userland.dropup_progress();
                    let item_h = DROPUP_ITEM_HEIGHT * d;
                    let pad = DROPUP_PADDING * d;
                    let num_items = REGISTERED_SCHEMES.len();
                    let full_menu_h = item_h * num_items as f32 + pad * 2.0;
                    let menu_h = full_menu_h * progress;
                    let menu_w = 140.0 * d;
                    let menu_x = bar_content_left + nav_offset;
                    let menu_y = bar_y - menu_h - 4.0 * d;
                    let corner_r = DROPUP_CORNER_RADIUS * d;

                    // Menu background — 95% opaque
                    let menu_bg_rgba = [
                        fg.r() as f32 / 255.0,
                        fg.g() as f32 / 255.0,
                        fg.b() as f32 / 255.0,
                        0.95,
                    ];
                    underline_rects.push(ColoredRect {
                        x: menu_x,
                        y: menu_y,
                        width: menu_w,
                        height: menu_h,
                        color: menu_bg_rgba,
                        corner_radius: corner_r,
                    });

                    // Build item buffers and highlight rects
                    let mut bufs = Vec::new();
                    if progress > 0.5 {
                        let current_scheme = self.userland.current_scheme();
                        for (i, &scheme) in REGISTERED_SCHEMES.iter().enumerate() {
                            let item_y = menu_y + pad + item_h * i as f32;
                            let is_current = scheme == current_scheme;
                            let is_hovered =
                                self.userland.dropup.hovered_index == Some(i);

                            if is_hovered || is_current {
                                let highlight_rgba = [1.0f32, 1.0, 1.0, if is_current { 0.15 } else { 0.08 }];
                                underline_rects.push(ColoredRect {
                                    x: menu_x + pad,
                                    y: item_y,
                                    width: menu_w - pad * 2.0,
                                    height: item_h,
                                    color: highlight_rgba,
                                    corner_radius: corner_r * 0.5,
                                });
                            }

                            let item_buf = make_text_buffer(
                                &mut render.font_system,
                                scheme,
                                status_bar_metrics(d),
                                menu_w - pad * 2.0,
                                glyphon::Attrs::new()
                                    .family(glyphon::Family::SansSerif),
                            );
                            let item_color = glyphon::Color::rgb(255, 255, 255);
                            let text_x = menu_x + pad;
                            let text_y = item_y;
                            bufs.push((item_buf, item_color, text_x, text_y));
                        }
                    }
                    dropup_buffers = bufs;
                    dropup_menu_bounds = Some(glyphon::TextBounds {
                        left: 0,
                        top: menu_y as i32,
                        right: (menu_x + menu_w) as i32,
                        bottom: (menu_y + menu_h) as i32,
                    });
                } else {
                    dropup_buffers = Vec::new();
                    dropup_menu_bounds = None;
                }

                // Animated progress bar while loading
                if self.userland.is_loading {
                    let elapsed = self.userland.load_start.elapsed().as_secs_f32();
                    let cycle = 1.5f32;
                    let t = (elapsed % cycle) / cycle;
                    let bar_width = viewport_w * 0.2;
                    let bar_x = t * (viewport_w + bar_width) - bar_width;
                    // Clamp to viewport
                    let clamped_x = bar_x.max(0.0);
                    let clamped_right = (bar_x + bar_width).min(viewport_w);
                    let clamped_width = (clamped_right - clamped_x).max(0.0);
                    if clamped_width > 0.0 {
                        let focus_rgba = [
                            palette.focus.r() as f32 / 255.0,
                            palette.focus.g() as f32 / 255.0,
                            palette.focus.b() as f32 / 255.0,
                            palette.focus.a() as f32 / 255.0,
                        ];
                        underline_rects.push(ColoredRect {
                            x: clamped_x,
                            y: viewport_h - PROGRESS_BAR_HEIGHT * d,
                            width: clamped_width,
                            height: PROGRESS_BAR_HEIGHT * d,
                            color: focus_rgba,
                            corner_radius: 0.0,
                        });
                    }
                }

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

                    // Top fade — background colour fading to transparent,
                    // replaces the titlebar and covers scrolling content
                    // beneath the traffic light buttons.
                    let fade_h = TITLEBAR_FADE_HEIGHT * d;
                    let strip_h = fade_h / TITLEBAR_FADE_STEPS as f32;
                    let bg = palette.background;
                    for i in 0..TITLEBAR_FADE_STEPS {
                        let t = i as f32 / TITLEBAR_FADE_STEPS as f32;
                        let alpha = 1.0 - t * t; // quadratic ease-out
                        underline_rects.push(ColoredRect {
                            x: 0.0,
                            y: strip_h * i as f32,
                            width: viewport_w,
                            height: strip_h + 1.0, // +1 avoids subpixel gaps
                            color: [bg.r as f32, bg.g as f32, bg.b as f32, alpha],
                            corner_radius: 0.0,
                        });
                    }

                    // All rects in one draw call (underlines, separators, progress bar, top fade)
                    render.rect_renderer.draw(
                        &render.device,
                        &render.queue,
                        &mut pass,
                        &underline_rects,
                        viewport_w,
                        viewport_h,
                    );

                    // Second text pass: dropup menu text (must render AFTER rects
                    // so it appears on top of the opaque menu background).
                    if let Some(bounds) = dropup_menu_bounds {
                        let dropup_areas: Vec<glyphon::TextArea> = dropup_buffers
                            .iter()
                            .map(|(buf, color, tx, ty)| glyphon::TextArea {
                                buffer: buf,
                                left: *tx,
                                top: *ty,
                                scale: 1.0,
                                bounds,
                                default_color: *color,
                                custom_glyphs: &[],
                            })
                            .collect();
                        render
                            .text_renderer
                            .prepare(
                                &render.device,
                                &render.queue,
                                &mut render.font_system,
                                &mut render.text_atlas,
                                &render.viewport,
                                dropup_areas,
                                &mut render.swash_cache,
                            )
                            .unwrap();
                        render
                            .text_renderer
                            .render(&render.text_atlas, &render.viewport, &mut pass)
                            .unwrap();
                    }
                }

                render.queue.submit(Some(encoder.finish()));
                frame.present();
                render.text_atlas.trim();
            }

            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        match self.nav_receiver.try_recv() {
            Ok(result) => {
                self.content.document = Some(result.document);
                self.userland.uri = result.uri;
                self.userland.is_loading = false;
                self.userland.animate_bar_height_if_needed();
                self.scroll_offset = 0.0;
                self.scroll_anim = None;
                self.focused_heading = None;
                self.rebuild_layout();
                self.clamp_scroll();
                if let Some(r) = &self.render {
                    r.window.request_redraw();
                }
            }
            Err(_) if self.userland.is_loading => {
                // Drive the progress bar animation while loading.
                if let Some(r) = &self.render {
                    r.window.request_redraw();
                }
            }
            Err(_) => {}
        }

        // Drive scroll animation.
        if let Some(anim) = &self.scroll_anim {
            match anim.tick() {
                Some(offset) => {
                    self.scroll_offset = offset;
                    if let Some(r) = &self.render {
                        r.window.request_redraw();
                    }
                }
                None => {
                    // Animation complete — snap to target.
                    let target = anim.to;
                    self.scroll_anim = None;
                    self.scroll_offset = target;
                    self.clamp_scroll();
                    self.update_a11y_tree();
                    if let Some(r) = &self.render {
                        r.window.request_redraw();
                    }
                }
            }
        }

        // Drive bar height animation.
        if self.userland.tick_bar_height() {
            self.clamp_scroll();
            self.rebuild_status_bar();
            if let Some(r) = &self.render {
                r.window.request_redraw();
            }
        }

        // Drive dropup animation.
        if self.userland.tick_dropup() {
            if let Some(r) = &self.render {
                r.window.request_redraw();
            }
        }

        // Drive cursor blink.
        if self.userland.input.focus == InputFocus::Focused {
            if let Some(r) = &self.render {
                r.window.request_redraw();
            }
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
    fn test_light_palette_warm_background() {
        let p = ColourMode::Light.palette();
        assert_eq!(p.background.r, 0.98);
        assert_eq!(p.background.g, 0.976);
        assert_eq!(p.background.b, 0.957);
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
            status: wallets_core::ProtocolStatus::ok("test"),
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

    #[test]
    fn test_a11y_focus_on_heading() {
        let doc = sample_doc();
        let heading_id = a11y_heading_node_id(&doc, 0).unwrap();
        let tree = build_a11y_tree(&doc, heading_id);
        assert_eq!(tree.focus, heading_id);
    }

}
