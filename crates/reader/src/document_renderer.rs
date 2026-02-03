//! Converts wallets_core::Document to NSAttributedString for display in NSTextView.
//!
//! Uses Tufte-inspired typography:
//! - Georgia for body text, Georgia Bold for headings
//! - Generous line spacing (1.55x font size)
//! - Colour palette from ColourMode

use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSColor, NSFont, NSMutableParagraphStyle};
use objc2_foundation::{ns_string, NSMutableAttributedString, NSString};
use wallets_core::{Block, Document, Inline};

use crate::ColourPalette;

// ---------------------------------------------------------------------------
// Heading tracking for keyboard navigation
// ---------------------------------------------------------------------------

/// A heading's position in the attributed string.
#[derive(Clone, Debug)]
pub struct HeadingPosition {
    /// Character index where the heading starts.
    pub location: usize,
    /// Heading level (1-6). Used for filtering by level in future.
    #[allow(dead_code)]
    pub level: u8,
}

/// Result of rendering a document.
pub struct RenderResult {
    /// The attributed string for display.
    pub attributed_string: Retained<NSMutableAttributedString>,
    /// Positions of all headings in document order.
    pub headings: Vec<HeadingPosition>,
}


// ---------------------------------------------------------------------------
// Typography constants (Tufte style) - all sizes at 90% for optimal rendering
// ---------------------------------------------------------------------------

/// Title: large, bold
const TITLE_SIZE: f64 = 30.0;
const TITLE_LINE_HEIGHT: f64 = 38.0;

/// Subtitle: medium, regular
const SUBTITLE_SIZE: f64 = 19.0;
const SUBTITLE_LINE_HEIGHT: f64 = 27.0;

/// Byline: small, light
const BYLINE_SIZE: f64 = 11.0;
const BYLINE_LINE_HEIGHT: f64 = 18.0;

/// Body text
const BODY_SIZE: f64 = 19.0;
const BODY_LINE_HEIGHT: f64 = 31.0;

/// Heading sizes
const H1_SIZE: f64 = 26.0;
const H1_LINE_HEIGHT: f64 = 36.0;
const H2_SIZE: f64 = 23.0;
const H2_LINE_HEIGHT: f64 = 32.0;
const H3_SIZE: f64 = 20.0;
const H3_LINE_HEIGHT: f64 = 29.0;
const H4_SIZE: f64 = 19.0;
const H4_LINE_HEIGHT: f64 = 31.0;

/// Code
const CODE_SIZE: f64 = 15.0;

/// Captions and placeholders
const CAPTION_SIZE: f64 = 13.5;
const CAPTION_LINE_HEIGHT: f64 = 20.0;

/// Block spacing (vertical space between blocks)
const BLOCK_SPACING: f64 = 20.0;

/// Extra space above headings
const HEADING_SPACE_ABOVE: f64 = 25.0;

// ---------------------------------------------------------------------------
// Current palette and font scale (from colour mode and user preference)
// ---------------------------------------------------------------------------

use std::cell::RefCell;

thread_local! {
    static CURRENT_PALETTE: RefCell<ColourPalette> = RefCell::new(ColourPalette::light());
    static FONT_SCALE: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) };
}

/// Minimum font scale (50%)
pub(crate) const MIN_FONT_SCALE: f64 = 0.5;
/// Maximum font scale (200%)
pub(crate) const MAX_FONT_SCALE: f64 = 2.0;
/// Scale step per Cmd+/Cmd- press
pub(crate) const FONT_SCALE_STEP: f64 = 0.1;

/// Set the current colour palette for rendering.
pub(crate) fn set_palette(palette: ColourPalette) {
    CURRENT_PALETTE.with(|p| *p.borrow_mut() = palette);
}

/// Get the current font scale factor.
pub(crate) fn font_scale() -> f64 {
    FONT_SCALE.with(|s| s.get())
}

/// Set the font scale factor (clamped to MIN_FONT_SCALE..MAX_FONT_SCALE).
pub(crate) fn set_font_scale(scale: f64) {
    let clamped = scale.clamp(MIN_FONT_SCALE, MAX_FONT_SCALE);
    FONT_SCALE.with(|s| s.set(clamped));
}

/// Scale a font size by the current scale factor.
fn scaled(size: f64) -> f64 {
    size * font_scale()
}

/// Get the current body text color.
fn color_body() -> [f64; 3] {
    CURRENT_PALETTE.with(|p| p.borrow().body)
}

/// Get the current heading color.
fn color_heading() -> [f64; 3] {
    CURRENT_PALETTE.with(|p| p.borrow().heading)
}

/// Get the current subtitle color.
fn color_subtitle() -> [f64; 3] {
    CURRENT_PALETTE.with(|p| p.borrow().subtitle)
}

/// Get the current secondary color.
fn color_secondary() -> [f64; 3] {
    CURRENT_PALETTE.with(|p| p.borrow().secondary)
}

/// Get the current byline color (plush red for small caps).
fn color_byline() -> [f64; 3] {
    CURRENT_PALETTE.with(|p| p.borrow().byline)
}

/// Get the current link color.
fn color_link() -> [f64; 3] {
    CURRENT_PALETTE.with(|p| p.borrow().link)
}

/// Get the current code color.
fn color_code() -> [f64; 3] {
    CURRENT_PALETTE.with(|p| p.borrow().code)
}

/// Get the current code background color.
fn color_code_bg() -> [f64; 3] {
    CURRENT_PALETTE.with(|p| p.borrow().code_bg)
}

/// Get the current quote bar color.
fn color_quote_bar() -> [f64; 3] {
    CURRENT_PALETTE.with(|p| p.borrow().quote_bar)
}

/// Get the current rule color.
fn color_rule() -> [f64; 3] {
    CURRENT_PALETTE.with(|p| p.borrow().rule)
}

// ---------------------------------------------------------------------------
// Render document
// ---------------------------------------------------------------------------

/// Render a Document to an NSMutableAttributedString for display in NSTextView.
pub(crate) fn render_document(doc: &Document, _mtm: MainThreadMarker) -> RenderResult {
    let attributed = NSMutableAttributedString::new();
    let mut headings = Vec::new();

    // Title (uses Georgia, not ET Book - matches original)
    if !doc.title.is_empty() {
        append_title(&attributed, &doc.title, scaled(TITLE_SIZE), scaled(TITLE_LINE_HEIGHT), color_heading());
        append_newline(&attributed);  // End title line
        append_spacing(&attributed, scaled(TITLE_SIZE));  // 1em bottom margin
    }

    // Subtitle
    if let Some(subtitle) = &doc.subtitle {
        append_styled(
            &attributed,
            subtitle,
            scaled(SUBTITLE_SIZE),
            scaled(SUBTITLE_LINE_HEIGHT),
            FontStyle::Regular,
            color_subtitle(),
        );
        append_spacing(&attributed, scaled(BLOCK_SPACING) * 1.2);
    }

    // Byline (small caps)
    if let Some(byline) = &doc.byline {
        let mut byline_parts = Vec::new();
        if !byline.authors.is_empty() {
            byline_parts.push(byline.authors.join(", "));
        }
        if let Some(source) = &byline.source {
            byline_parts.push(source.clone());
        }
        if let Some(date) = &byline.date {
            byline_parts.push(date.clone());
        }
        if !byline_parts.is_empty() {
            let byline_text = byline_parts.join(" · ");
            append_styled(
                &attributed,
                &byline_text,
                scaled(BYLINE_SIZE),
                scaled(BYLINE_LINE_HEIGHT),
                FontStyle::SmallCaps,
                color_byline(),
            );
            append_spacing(&attributed, scaled(BLOCK_SPACING) * 2.0);  // more space before body content
        }
    }

    // Blocks
    for block in &doc.blocks {
        render_block(&attributed, block, &mut headings);
    }

    RenderResult {
        attributed_string: attributed,
        headings,
    }
}

fn render_block(attributed: &NSMutableAttributedString, block: &Block, headings: &mut Vec<HeadingPosition>) {
    match block {
        Block::Heading { level, text, .. } => {
            // Extra space above headings (less for H3 which flows more like body text)
            if *level != 3 {
                append_spacing(attributed, scaled(HEADING_SPACE_ABOVE));
            } else {
                append_spacing(attributed, scaled(BLOCK_SPACING));
            }

            // Record heading position for keyboard navigation
            headings.push(HeadingPosition {
                location: attributed.length(),
                level: *level,
            });

            let (size, line_height, style) = match level {
                1 => (scaled(H1_SIZE), scaled(H1_LINE_HEIGHT), FontStyle::Bold),
                2 => (scaled(H2_SIZE), scaled(H2_LINE_HEIGHT), FontStyle::Bold),
                3 => (scaled(H3_SIZE), scaled(H3_LINE_HEIGHT), FontStyle::Italic),  // H3: regular weight, italic
                _ => (scaled(H4_SIZE), scaled(H4_LINE_HEIGHT), FontStyle::Bold),
            };
            let plain = inlines_to_plain_text(text);
            append_styled(attributed, &plain, size, line_height, style, color_heading());
            append_newline(attributed);  // End heading line

            // 1em bottom margin for all headings
            append_spacing(attributed, size);
        }

        Block::Paragraph(inlines) => {
            append_spacing(attributed, scaled(BLOCK_SPACING) * 0.4);  // Small top padding
            render_inlines(attributed, inlines);
            append_spacing(attributed, scaled(BLOCK_SPACING));
        }

        Block::UnorderedList(items) => {
            for item in items {
                append_styled(attributed, "•  ", scaled(BODY_SIZE), scaled(BODY_LINE_HEIGHT), FontStyle::Regular, color_body());
                for content_block in &item.content {
                    if let Block::Paragraph(inlines) = content_block {
                        render_inlines(attributed, inlines);
                    }
                }
                append_newline(attributed);
            }
            append_spacing(attributed, scaled(BLOCK_SPACING) * 0.5);
        }

        Block::OrderedList { items, start } => {
            for (i, item) in items.iter().enumerate() {
                let num = *start as usize + i;
                append_styled(
                    attributed,
                    &format!("{}.  ", num),
                    scaled(BODY_SIZE),
                    scaled(BODY_LINE_HEIGHT),
                    FontStyle::Regular,
                    color_body(),
                );
                for content_block in &item.content {
                    if let Block::Paragraph(inlines) = content_block {
                        render_inlines(attributed, inlines);
                    }
                }
                append_newline(attributed);
            }
            append_spacing(attributed, scaled(BLOCK_SPACING) * 0.5);
        }

        Block::CodeBlock { code, .. } => {
            append_code_block(attributed, code);
            append_spacing(attributed, scaled(BLOCK_SPACING));
        }

        Block::BlockQuote(blocks) => {
            append_styled(attributed, "│  ", scaled(BODY_SIZE), scaled(BODY_LINE_HEIGHT), FontStyle::Regular, color_quote_bar());
            for inner in blocks {
                if let Block::Paragraph(inlines) = inner {
                    render_inlines_italic(attributed, inlines);
                }
            }
            append_spacing(attributed, scaled(BLOCK_SPACING));
        }

        Block::Image { alt, .. } => {
            append_styled(
                attributed,
                &format!("[Image: {}]", alt),
                scaled(CAPTION_SIZE),
                scaled(CAPTION_LINE_HEIGHT),
                FontStyle::Italic,
                color_secondary(),
            );
            append_spacing(attributed, scaled(BLOCK_SPACING));
        }

        Block::Figure { alt, caption, .. } => {
            append_styled(
                attributed,
                &format!("[Figure: {}]", alt),
                scaled(CAPTION_SIZE),
                scaled(CAPTION_LINE_HEIGHT),
                FontStyle::Italic,
                color_secondary(),
            );
            append_newline(attributed);
            let caption_text = inlines_to_plain_text(caption);
            append_styled(
                attributed,
                &caption_text,
                scaled(CAPTION_SIZE),
                scaled(CAPTION_LINE_HEIGHT),
                FontStyle::Regular,
                color_secondary(),
            );
            append_spacing(attributed, scaled(BLOCK_SPACING));
        }

        Block::Table { .. } => {
            append_styled(
                attributed,
                "[Table]",
                scaled(CAPTION_SIZE),
                scaled(CAPTION_LINE_HEIGHT),
                FontStyle::Italic,
                color_secondary(),
            );
            append_spacing(attributed, scaled(BLOCK_SPACING));
        }

        Block::ThematicBreak => {
            append_styled(
                attributed,
                "─────────────────────────────",
                scaled(CAPTION_SIZE),
                scaled(CAPTION_LINE_HEIGHT),
                FontStyle::Regular,
                color_rule(),
            );
            append_spacing(attributed, scaled(BLOCK_SPACING));
        }
    }
}

fn render_inlines(attributed: &NSMutableAttributedString, inlines: &[Inline]) {
    for inline in inlines {
        render_inline(attributed, inline);
    }
}

fn render_inlines_italic(attributed: &NSMutableAttributedString, inlines: &[Inline]) {
    for inline in inlines {
        match inline {
            Inline::Text(text) => {
                append_styled(attributed, text, scaled(BODY_SIZE), scaled(BODY_LINE_HEIGHT), FontStyle::Italic, color_body());
            }
            Inline::Strong(children) => {
                let text = inlines_to_plain_text(children);
                append_styled(attributed, &text, scaled(BODY_SIZE), scaled(BODY_LINE_HEIGHT), FontStyle::BoldItalic, color_body());
            }
            _ => render_inline(attributed, inline),
        }
    }
}

fn render_inline(attributed: &NSMutableAttributedString, inline: &Inline) {
    match inline {
        Inline::Text(text) => {
            append_styled(attributed, text, scaled(BODY_SIZE), scaled(BODY_LINE_HEIGHT), FontStyle::Regular, color_body());
        }
        Inline::Strong(children) => {
            let text = inlines_to_plain_text(children);
            append_styled(attributed, &text, scaled(BODY_SIZE), scaled(BODY_LINE_HEIGHT), FontStyle::Bold, color_body());
        }
        Inline::Emphasis(children) => {
            let text = inlines_to_plain_text(children);
            append_styled(attributed, &text, scaled(BODY_SIZE), scaled(BODY_LINE_HEIGHT), FontStyle::Italic, color_body());
        }
        Inline::Link { content, url } => {
            let text = inlines_to_plain_text(content);
            append_link(attributed, &text, url, scaled(BODY_SIZE), scaled(BODY_LINE_HEIGHT), color_link());
        }
        Inline::Code(text) => {
            append_code_inline(attributed, text);
        }
        Inline::Superscript(children) => {
            let text = inlines_to_plain_text(children);
            append_styled(attributed, &text, scaled(BYLINE_SIZE), scaled(BYLINE_LINE_HEIGHT), FontStyle::Regular, color_secondary());
        }
        Inline::Subscript(children) => {
            let text = inlines_to_plain_text(children);
            append_styled(attributed, &text, scaled(BYLINE_SIZE), scaled(BYLINE_LINE_HEIGHT), FontStyle::Regular, color_secondary());
        }
    }
}

fn inlines_to_plain_text(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        collect_text(inline, &mut out);
    }
    out
}

fn collect_text(inline: &Inline, out: &mut String) {
    match inline {
        Inline::Text(t) => out.push_str(t),
        Inline::Strong(c) | Inline::Emphasis(c) | Inline::Superscript(c) | Inline::Subscript(c) => {
            for child in c {
                collect_text(child, out);
            }
        }
        Inline::Link { content, .. } => {
            for child in content {
                collect_text(child, out);
            }
        }
        Inline::Code(t) => out.push_str(t),
    }
}

// ---------------------------------------------------------------------------
// Text styling helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum FontStyle {
    Regular,
    Bold,
    Italic,
    BoldItalic,
    SmallCaps,  // For byline
    Icon,       // Phosphor icon font
}

/// Create NSFont directly from the stored CGFont.
/// This bypasses name lookup which may be causing font substitution issues.
fn cgfont_to_nsfont(style: FontStyle, size: f64) -> Option<Retained<NSFont>> {
    use objc2_app_kit::NSFontDescriptor;
    use std::ffi::c_void;

    #[link(name = "CoreText", kind = "framework")]
    extern "C" {
        fn CTFontCreateWithGraphicsFont(
            graphics_font: *const c_void,  // CGFontRef
            size: f64,
            matrix: *const c_void,  // CGAffineTransform*
            attributes: *const c_void,  // CTFontDescriptorRef
        ) -> *mut c_void;  // CTFontRef
        fn CTFontCopyFontDescriptor(font: *const c_void) -> *mut c_void;  // CTFontDescriptorRef
        fn CTFontCopyPostScriptName(font: *const c_void) -> *mut c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringGetCString(
            string: *const c_void,
            buffer: *mut i8,
            buffer_size: i64,
            encoding: u32,
        ) -> bool;
        fn CFRelease(cf: *mut c_void);
    }

    // Get the appropriate CGFont from main.rs globals
    let cg_font_ptr = match style {
        FontStyle::Regular | FontStyle::SmallCaps => crate::ETBOOK_ROMAN.get().map(|p| p.0),
        FontStyle::Bold => crate::ETBOOK_BOLD.get().map(|p| p.0),
        FontStyle::Italic | FontStyle::BoldItalic => crate::ETBOOK_ITALIC.get().map(|p| p.0),
        FontStyle::Icon => crate::PHOSPHOR_LIGHT_FONT.get().map(|p| p.0),
    };

    let cg_font = cg_font_ptr?;

    let ct_font = unsafe {
        CTFontCreateWithGraphicsFont(
            cg_font,
            size,
            std::ptr::null(),
            std::ptr::null(),
        )
    };

    if ct_font.is_null() {
        eprintln!("CTFontCreateWithGraphicsFont returned NULL for {:?}", style);
        return None;
    }

    // Debug: log font info once
    use std::sync::OnceLock;
    static LOGGED: OnceLock<()> = OnceLock::new();
    LOGGED.get_or_init(|| {
        let ps_name = unsafe { CTFontCopyPostScriptName(ct_font) };
        if !ps_name.is_null() {
            let mut buf = [0i8; 256];
            let ok = unsafe { CFStringGetCString(ps_name, buf.as_mut_ptr(), 256, 0x08000100) };
            if ok {
                let cstr = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) };
                eprintln!("DEBUG: CTFont PostScript name: '{}'", cstr.to_string_lossy());
            }
            unsafe { CFRelease(ps_name) };
        }
    });

    // Get the font descriptor from CTFont, then create NSFont from it.
    // NSFontDescriptor and CTFontDescriptor are toll-free bridged.
    let ct_descriptor = unsafe { CTFontCopyFontDescriptor(ct_font) };
    if ct_descriptor.is_null() {
        eprintln!("CTFontCopyFontDescriptor returned NULL");
        unsafe { CFRelease(ct_font) };
        return None;
    }

    // CTFontDescriptor -> NSFontDescriptor (toll-free bridged)
    let ns_descriptor = unsafe {
        Retained::from_raw(ct_descriptor as *mut NSFontDescriptor)?
    };

    // Release the CTFont since we've extracted the descriptor
    unsafe { CFRelease(ct_font) };

    // Create NSFont from the descriptor
    let ns_font = NSFont::fontWithDescriptor_size(&ns_descriptor, size);

    if let Some(ref font) = ns_font {
        static LOGGED_NS: OnceLock<()> = OnceLock::new();
        LOGGED_NS.get_or_init(|| {
            eprintln!("DEBUG: NSFont fontName: '{}'", font.fontName());
        });
    }

    ns_font
}

fn append_styled(
    attributed: &NSMutableAttributedString,
    text: &str,
    font_size: f64,
    line_height: f64,
    style: FontStyle,
    color: [f64; 3],
) {
    // For small caps, convert to uppercase and use slightly smaller size
    let (display_text, adjusted_size) = if matches!(style, FontStyle::SmallCaps) {
        (text.to_uppercase(), font_size * 0.85)
    } else {
        (text.to_string(), font_size)
    };

    let ns_string = NSString::from_str(&display_text);

    // Create font directly from CGFont (bypasses name lookup issues)
    let font = match cgfont_to_nsfont(style, adjusted_size) {
        Some(f) => f,
        None => {
            eprintln!("WARN: CGFont->CTFont failed for {:?}, using Georgia", style);
            NSFont::fontWithName_size(ns_string!("Georgia"), adjusted_size)
                .unwrap_or_else(|| NSFont::systemFontOfSize(adjusted_size))
        }
    };

    let ns_color = NSColor::colorWithSRGBRed_green_blue_alpha(color[0], color[1], color[2], 1.0);

    // Create paragraph style with line spacing
    let para_style = NSMutableParagraphStyle::new();
    para_style.setMinimumLineHeight(line_height);
    para_style.setMaximumLineHeight(line_height);

    let segment = NSMutableAttributedString::new();
    segment.replaceCharactersInRange_withString(
        objc2_foundation::NSRange::new(0, 0),
        &ns_string,
    );

    let range = objc2_foundation::NSRange::new(0, ns_string.length());

    unsafe {
        segment.addAttribute_value_range(
            objc2_app_kit::NSFontAttributeName,
            &font,
            range,
        );
        segment.addAttribute_value_range(
            objc2_app_kit::NSForegroundColorAttributeName,
            &ns_color,
            range,
        );
        segment.addAttribute_value_range(
            objc2_app_kit::NSParagraphStyleAttributeName,
            &para_style,
            range,
        );

        // Add letter spacing (kern)
        let kern_value = if matches!(style, FontStyle::SmallCaps) {
            1.5  // More spacing for small caps
        } else {
            0.3  // Slight spacing for body text
        };
        let kern = objc2_foundation::NSNumber::new_f64(kern_value);
        segment.addAttribute_value_range(
            objc2_app_kit::NSKernAttributeName,
            &kern,
            range,
        );
    }

    attributed.appendAttributedString(&segment);
}

/// Append title text using Georgia font (matches original renderer)
fn append_title(
    attributed: &NSMutableAttributedString,
    text: &str,
    font_size: f64,
    line_height: f64,
    color: [f64; 3],
) {
    let ns_string = NSString::from_str(text);

    // Use Georgia for title (matches original glyphon renderer)
    let font = NSFont::fontWithName_size(ns_string!("Georgia"), font_size)
        .unwrap_or_else(|| NSFont::systemFontOfSize(font_size));

    let ns_color = NSColor::colorWithSRGBRed_green_blue_alpha(color[0], color[1], color[2], 1.0);

    let para_style = NSMutableParagraphStyle::new();
    para_style.setMinimumLineHeight(line_height);
    para_style.setMaximumLineHeight(line_height);

    let segment = NSMutableAttributedString::new();
    segment.replaceCharactersInRange_withString(
        objc2_foundation::NSRange::new(0, 0),
        &ns_string,
    );

    let range = objc2_foundation::NSRange::new(0, ns_string.length());
    unsafe {
        segment.addAttribute_value_range(
            objc2_app_kit::NSFontAttributeName,
            &font,
            range,
        );
        segment.addAttribute_value_range(
            objc2_app_kit::NSForegroundColorAttributeName,
            &ns_color,
            range,
        );
        segment.addAttribute_value_range(
            objc2_app_kit::NSParagraphStyleAttributeName,
            &para_style,
            range,
        );
        // Add letter spacing for title (generous kerning)
        let kern = objc2_foundation::NSNumber::new_f64(1.0);
        segment.addAttribute_value_range(
            objc2_app_kit::NSKernAttributeName,
            &kern,
            range,
        );
    }

    attributed.appendAttributedString(&segment);
}

/// Check if a URL is an external link (not a Wikipedia internal link)
fn is_external_link(url: &str) -> bool {
    // Internal links start with /wiki/ or are full Wikipedia URLs
    if url.starts_with("/wiki/") {
        return false;
    }
    if url.starts_with("https://en.wikipedia.org/wiki/")
        || url.starts_with("https://wikipedia.org/wiki/")
        || url.starts_with("#")
    {
        return false;
    }
    // Everything else is external
    true
}

/// External link indicator character (Phosphor arrow-square-out icon)
/// Codepoint 61731 (0xF123) from Phosphor Light font
const EXTERNAL_LINK_ICON: char = '\u{F123}';

/// Append a clickable link with underline
fn append_link(
    attributed: &NSMutableAttributedString,
    text: &str,
    url: &str,
    font_size: f64,
    line_height: f64,
    color: [f64; 3],
) {
    let is_external = is_external_link(url);

    // Text part (with ET Book font)
    let text_ns = NSString::from_str(text);

    let font = match cgfont_to_nsfont(FontStyle::Regular, font_size) {
        Some(f) => f,
        None => NSFont::fontWithName_size(ns_string!("Georgia"), font_size)
            .unwrap_or_else(|| NSFont::systemFontOfSize(font_size)),
    };

    let ns_color = NSColor::colorWithSRGBRed_green_blue_alpha(color[0], color[1], color[2], 1.0);

    let para_style = NSMutableParagraphStyle::new();
    para_style.setMinimumLineHeight(line_height);
    para_style.setMaximumLineHeight(line_height);

    // Create URL for the link
    let url_string = NSString::from_str(url);
    let ns_url = objc2_foundation::NSURL::URLWithString(&url_string);

    // Build the text segment
    let segment = NSMutableAttributedString::new();
    segment.replaceCharactersInRange_withString(
        objc2_foundation::NSRange::new(0, 0),
        &text_ns,
    );

    let text_range = objc2_foundation::NSRange::new(0, text_ns.length());

    unsafe {
        segment.addAttribute_value_range(
            objc2_app_kit::NSFontAttributeName,
            &font,
            text_range,
        );
        segment.addAttribute_value_range(
            objc2_app_kit::NSForegroundColorAttributeName,
            &ns_color,
            text_range,
        );
        segment.addAttribute_value_range(
            objc2_app_kit::NSParagraphStyleAttributeName,
            &para_style,
            text_range,
        );

        // No underline - Tufte style uses color alone for links
        // (underlines were visually heavy)

        // Add link URL
        if let Some(ref url) = ns_url {
            segment.addAttribute_value_range(
                objc2_app_kit::NSLinkAttributeName,
                url,
                text_range,
            );
        }

        // Letter spacing
        let kern = objc2_foundation::NSNumber::new_f64(0.3);
        segment.addAttribute_value_range(
            objc2_app_kit::NSKernAttributeName,
            &kern,
            text_range,
        );
    }

    attributed.appendAttributedString(&segment);

    // Add external link icon with Phosphor font (if external)
    if is_external {
        // Thin space + icon character
        let icon_text = format!("\u{2009}{}", EXTERNAL_LINK_ICON);
        let icon_ns = NSString::from_str(&icon_text);

        // Use Phosphor font for the icon, slightly smaller than body
        let icon_size = font_size * 0.85;
        let icon_font = match cgfont_to_nsfont(FontStyle::Icon, icon_size) {
            Some(f) => f,
            None => NSFont::systemFontOfSize(icon_size),
        };

        let icon_segment = NSMutableAttributedString::new();
        icon_segment.replaceCharactersInRange_withString(
            objc2_foundation::NSRange::new(0, 0),
            &icon_ns,
        );

        let icon_range = objc2_foundation::NSRange::new(0, icon_ns.length());

        unsafe {
            icon_segment.addAttribute_value_range(
                objc2_app_kit::NSFontAttributeName,
                &icon_font,
                icon_range,
            );
            icon_segment.addAttribute_value_range(
                objc2_app_kit::NSForegroundColorAttributeName,
                &ns_color,
                icon_range,
            );
            icon_segment.addAttribute_value_range(
                objc2_app_kit::NSParagraphStyleAttributeName,
                &para_style,
                icon_range,
            );

            // Make icon clickable too
            if let Some(ref url) = ns_url {
                icon_segment.addAttribute_value_range(
                    objc2_app_kit::NSLinkAttributeName,
                    url,
                    icon_range,
                );
            }
        }

        attributed.appendAttributedString(&icon_segment);
    }
}

fn append_code_inline(attributed: &NSMutableAttributedString, text: &str) {
    let ns_string = NSString::from_str(text);
    let code_size = scaled(CODE_SIZE);

    let font = NSFont::fontWithName_size(ns_string!("Menlo"), code_size)
        .or_else(|| NSFont::fontWithName_size(ns_string!("Monaco"), code_size))
        .unwrap_or_else(|| unsafe {
            NSFont::monospacedSystemFontOfSize_weight(code_size, objc2_app_kit::NSFontWeightRegular)
        });

    let code_color = color_code();
    let code_bg = color_code_bg();
    let ns_color = NSColor::colorWithSRGBRed_green_blue_alpha(code_color[0], code_color[1], code_color[2], 1.0);
    let bg_color = NSColor::colorWithSRGBRed_green_blue_alpha(code_bg[0], code_bg[1], code_bg[2], 1.0);

    let segment = NSMutableAttributedString::new();
    segment.replaceCharactersInRange_withString(
        objc2_foundation::NSRange::new(0, 0),
        &ns_string,
    );

    let range = objc2_foundation::NSRange::new(0, ns_string.length());
    unsafe {
        segment.addAttribute_value_range(
            objc2_app_kit::NSFontAttributeName,
            &font,
            range,
        );
        segment.addAttribute_value_range(
            objc2_app_kit::NSForegroundColorAttributeName,
            &ns_color,
            range,
        );
        segment.addAttribute_value_range(
            objc2_app_kit::NSBackgroundColorAttributeName,
            &bg_color,
            range,
        );
    }

    attributed.appendAttributedString(&segment);
}

fn append_code_block(attributed: &NSMutableAttributedString, code: &str) {
    let ns_string = NSString::from_str(code);
    let code_size = scaled(CODE_SIZE);
    let code_line_height = scaled(23.0);  // Code block line height

    let font = NSFont::fontWithName_size(ns_string!("Menlo"), code_size)
        .or_else(|| NSFont::fontWithName_size(ns_string!("Monaco"), code_size))
        .unwrap_or_else(|| unsafe {
            NSFont::monospacedSystemFontOfSize_weight(code_size, objc2_app_kit::NSFontWeightRegular)
        });

    let code_color = color_code();
    let code_bg = color_code_bg();
    let ns_color = NSColor::colorWithSRGBRed_green_blue_alpha(code_color[0], code_color[1], code_color[2], 1.0);
    let bg_color = NSColor::colorWithSRGBRed_green_blue_alpha(code_bg[0], code_bg[1], code_bg[2], 1.0);

    // Paragraph style for code blocks
    let para_style = NSMutableParagraphStyle::new();
    para_style.setMinimumLineHeight(code_line_height);
    para_style.setMaximumLineHeight(code_line_height);

    let segment = NSMutableAttributedString::new();
    segment.replaceCharactersInRange_withString(
        objc2_foundation::NSRange::new(0, 0),
        &ns_string,
    );

    let range = objc2_foundation::NSRange::new(0, ns_string.length());
    unsafe {
        segment.addAttribute_value_range(
            objc2_app_kit::NSFontAttributeName,
            &font,
            range,
        );
        segment.addAttribute_value_range(
            objc2_app_kit::NSForegroundColorAttributeName,
            &ns_color,
            range,
        );
        segment.addAttribute_value_range(
            objc2_app_kit::NSBackgroundColorAttributeName,
            &bg_color,
            range,
        );
        segment.addAttribute_value_range(
            objc2_app_kit::NSParagraphStyleAttributeName,
            &para_style,
            range,
        );
    }

    attributed.appendAttributedString(&segment);
}

fn append_spacing(attributed: &NSMutableAttributedString, height: f64) {
    let ns_string = NSString::from_str("\n");

    // Use a small font with the spacing as line height
    let font = NSFont::systemFontOfSize(1.0);

    let para_style = NSMutableParagraphStyle::new();
    para_style.setMinimumLineHeight(height);
    para_style.setMaximumLineHeight(height);

    let segment = NSMutableAttributedString::new();
    segment.replaceCharactersInRange_withString(
        objc2_foundation::NSRange::new(0, 0),
        &ns_string,
    );

    let range = objc2_foundation::NSRange::new(0, ns_string.length());
    unsafe {
        segment.addAttribute_value_range(
            objc2_app_kit::NSFontAttributeName,
            &font,
            range,
        );
        segment.addAttribute_value_range(
            objc2_app_kit::NSParagraphStyleAttributeName,
            &para_style,
            range,
        );
    }

    attributed.appendAttributedString(&segment);
}

fn append_newline(attributed: &NSMutableAttributedString) {
    let ns_string = NSString::from_str("\n");
    let font = NSFont::systemFontOfSize(BODY_SIZE);

    let segment = NSMutableAttributedString::new();
    segment.replaceCharactersInRange_withString(
        objc2_foundation::NSRange::new(0, 0),
        &ns_string,
    );

    let range = objc2_foundation::NSRange::new(0, ns_string.length());
    unsafe {
        segment.addAttribute_value_range(
            objc2_app_kit::NSFontAttributeName,
            &font,
            range,
        );
    }

    attributed.appendAttributedString(&segment);
}
