//! Userland — the persistent control surface.
//!
//! Three-layer architecture:
//! 1. **Userland** (bottom): Dark surface with view thumbnails, URL input, "+" button
//! 2. **View** (middle): Current document as a card (shrinks when userland revealed)
//! 3. **Overlay** (top): Floating controls - title bar, back/forward, hamburger
//!
//! Views are disposable document containers that live ON TOP of the userland.
//! The userland can be revealed to show thumbnails and create new views.
//! The goal is minimal interface while reading — no clutter or distracting tools.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::{define_class, ClassType, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSButton, NSTextField, NSView};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use objc2_quartz_core::CALayer;

// ---------------------------------------------------------------------------
// PillTextField — NSTextField subclass with rounded focus ring
// ---------------------------------------------------------------------------

/// Horizontal padding inside the pill container. The focus ring mask expands
/// to cover the full pill shape rather than just the inset text field.
const INPUT_PADDING: f64 = 12.0;

define_class!(
    #[unsafe(super(NSTextField))]
    #[thread_kind = MainThreadOnly]
    #[name = "PillTextField"]
    pub(crate) struct PillTextField;

    unsafe impl NSObjectProtocol for PillTextField {}

    #[allow(non_snake_case)]
    impl PillTextField {
        /// Return the bounds for the focus ring mask — expanded to cover the pill container.
        #[unsafe(method(focusRingMaskBounds))]
        fn focusRingMaskBounds(&self) -> NSRect {
            let bounds: NSRect = unsafe { objc2::msg_send![super(self), bounds] };
            NSRect::new(
                NSPoint::new(-INPUT_PADDING, 0.0),
                NSSize::new(bounds.size.width + INPUT_PADDING * 2.0, bounds.size.height),
            )
        }

        /// Draw a rounded rect focus ring mask matching the pill shape.
        #[unsafe(method(drawFocusRingMask))]
        fn drawFocusRingMask(&self) {
            let mask_bounds: NSRect = unsafe { objc2::msg_send![self, focusRingMaskBounds] };
            let radius = mask_bounds.size.height / 2.0;
            unsafe {
                let path: *mut objc2::runtime::AnyObject = objc2::msg_send![
                    objc2::class!(NSBezierPath),
                    bezierPathWithRoundedRect: mask_bounds,
                    xRadius: radius,
                    yRadius: radius
                ];
                let _: () = objc2::msg_send![path, fill];
            }
        }
    }
);

// ColourMode is used via crate::COLOUR_MODE

// ---------------------------------------------------------------------------
// Constants — Layout
// ---------------------------------------------------------------------------

/// Height of the control bar.
pub(crate) const CONTROL_BAR_HEIGHT: f64 = 36.0;

/// Control bar width as percentage of window width.
pub(crate) const CONTROL_BAR_WIDTH_PERCENT: f64 = 0.96;

/// Control bar vertical offset as percentage of window height from bottom.
pub(crate) const CONTROL_BAR_BOTTOM_PERCENT: f64 = 0.02;

/// Padding inside the control bar.
pub(crate) const CONTROL_BAR_PADDING: f64 = 8.0;

/// Corner radius for control bar (fully rounded = half height).
pub(crate) const CONTROL_BAR_RADIUS: f64 = 18.0;

/// Width of protocol selector.
pub(crate) const PROTOCOL_SELECTOR_WIDTH: f64 = 70.0;

/// Width of navigation buttons (back/forward).
pub(crate) const NAV_BUTTON_WIDTH: f64 = 28.0;

/// Width of hamburger/menu button.
pub(crate) const MENU_BUTTON_WIDTH: f64 = 28.0;

/// Width reserved for status panel on the right of control bar (legacy).
pub(crate) const STATUS_PANEL_WIDTH: f64 = 200.0;

// ---------------------------------------------------------------------------
// Constants — Thumbnails
// ---------------------------------------------------------------------------

/// Width of the thumbnail panel on the LEFT when userland is revealed.
pub(crate) const THUMBNAIL_PANEL_WIDTH: f64 = 120.0;

/// Width of a view thumbnail.
pub(crate) const THUMBNAIL_WIDTH: f64 = 80.0;

/// Height of a view thumbnail (16:10 aspect ratio).
pub(crate) const THUMBNAIL_HEIGHT: f64 = 50.0;

/// Spacing between thumbnails.
pub(crate) const THUMBNAIL_SPACING: f64 = 12.0;

/// Padding around thumbnail panel.
pub(crate) const THUMBNAIL_PADDING: f64 = 16.0;

/// Corner radius for thumbnails.
pub(crate) const THUMBNAIL_RADIUS: f64 = 6.0;

// ---------------------------------------------------------------------------
// Constants — View Card
// ---------------------------------------------------------------------------

/// Corner radius for the content card when userland is revealed.
pub(crate) const CARD_CORNER_RADIUS: f64 = 12.0;

/// Inset from window edges when view is a card.
pub(crate) const CARD_INSET: f64 = 8.0;

/// Animation duration for userland transitions.
pub(crate) const ANIMATION_DURATION: f64 = 0.25;

// ---------------------------------------------------------------------------
// Constants — Overlay
// ---------------------------------------------------------------------------

/// Height of overlay tab bar at top.
pub(crate) const OVERLAY_HEIGHT: f64 = 36.0;

/// Padding inside the overlay.
pub(crate) const OVERLAY_PADDING: f64 = 12.0;

/// Width of the overlay panel (title + close button).
pub(crate) const OVERLAY_WIDTH: f64 = 200.0;

// ---------------------------------------------------------------------------
// Constants — Legacy (to be removed)
// ---------------------------------------------------------------------------

/// Width of side panel when visible (deprecated, use THUMBNAIL_PANEL_WIDTH).
pub(crate) const SIDE_PANEL_WIDTH: f64 = 250.0;

/// Height of tab bar at top (deprecated, use OVERLAY_HEIGHT).
pub(crate) const TAB_BAR_HEIGHT: f64 = 36.0;

/// Tab bar padding (deprecated, use OVERLAY_PADDING).
pub(crate) const TAB_BAR_PADDING: f64 = 12.0;

// ---------------------------------------------------------------------------
// View State
// ---------------------------------------------------------------------------

/// Represents a single document view.
#[allow(dead_code)]  // Scaffolding for multi-view support (Sprint 2)
#[derive(Clone)]
pub(crate) struct ViewState {
    /// Unique identifier for this view.
    pub(crate) id: u64,
    /// URL of the document in this view.
    pub(crate) url: String,
    /// Title of the document.
    pub(crate) title: String,
    /// Scroll position (Y offset) to preserve when switching.
    pub(crate) scroll_y: f64,
    /// Whether this view has a loaded document.
    pub(crate) has_document: bool,
}

#[allow(dead_code)]  // Scaffolding for multi-view support (Sprint 2)
impl ViewState {
    pub(crate) fn new(id: u64) -> Self {
        Self {
            id,
            url: String::new(),
            title: String::new(),
            scroll_y: 0.0,
            has_document: false,
        }
    }

    pub(crate) fn with_url(id: u64, url: &str) -> Self {
        Self {
            id,
            url: url.to_string(),
            title: String::new(),
            scroll_y: 0.0,
            has_document: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Userland State
// ---------------------------------------------------------------------------

/// The complete state of the Userland layer.
pub(crate) struct UserlandState {
    /// Whether the userland is revealed (showing thumbnails, view becomes a card).
    pub(crate) revealed: bool,
    /// Whether the overlay is visible (title bar, controls).
    pub(crate) overlay_visible: bool,
    /// All open views.
    pub(crate) views: Vec<ViewState>,
    /// ID of the currently active view (None if no views open).
    pub(crate) active_view_id: Option<u64>,
    /// Counter for generating unique view IDs.
    next_view_id: u64,
    /// Animation progress (0.0 = hidden, 1.0 = revealed).
    pub(crate) reveal_progress: f64,
    /// Whether an animation is in progress.
    pub(crate) animating: bool,
}

impl Default for UserlandState {
    fn default() -> Self {
        Self::new()
    }
}

impl UserlandState {
    pub(crate) fn new() -> Self {
        Self {
            revealed: true,  // Start revealed when no views
            overlay_visible: true,
            views: Vec::new(),
            active_view_id: None,
            next_view_id: 1,
            reveal_progress: 1.0,  // Start fully revealed
            animating: false,
        }
    }

    /// Toggle userland visibility (reveal/hide).
    pub(crate) fn toggle_revealed(&mut self) {
        self.revealed = !self.revealed;
        self.animating = true;
    }

    /// Reveal the userland (show thumbnails, view becomes card).
    pub(crate) fn reveal(&mut self) {
        if !self.revealed {
            self.revealed = true;
            self.animating = true;
        }
    }

    /// Hide the userland (view fills window).
    pub(crate) fn hide(&mut self) {
        if self.revealed {
            self.revealed = false;
            self.animating = true;
        }
    }

    /// Toggle overlay visibility.
    pub(crate) fn toggle_overlay(&mut self) {
        self.overlay_visible = !self.overlay_visible;
    }

    // Legacy compatibility
    #[allow(dead_code)]
    pub(crate) fn toggle_visibility(&mut self) {
        self.toggle_revealed();
    }

    #[allow(dead_code)]
    pub(crate) fn toggle_side_panel(&mut self) {
        self.toggle_revealed();
    }

    /// Create a new view and return its ID.
    pub(crate) fn create_view(&mut self) -> u64 {
        let id = self.next_view_id;
        self.next_view_id += 1;
        self.views.push(ViewState::new(id));
        self.active_view_id = Some(id);
        id
    }

    /// Create a new view with a URL and return its ID.
    pub(crate) fn create_view_with_url(&mut self, url: &str) -> u64 {
        let id = self.next_view_id;
        self.next_view_id += 1;
        self.views.push(ViewState::with_url(id, url));
        self.active_view_id = Some(id);
        id
    }

    /// Get the active view.
    pub(crate) fn active_view(&self) -> Option<&ViewState> {
        self.active_view_id
            .and_then(|id| self.views.iter().find(|v| v.id == id))
    }

    /// Get the active view mutably.
    pub(crate) fn active_view_mut(&mut self) -> Option<&mut ViewState> {
        let id = self.active_view_id?;
        self.views.iter_mut().find(|v| v.id == id)
    }

    /// Switch to a different view by ID.
    pub(crate) fn switch_to_view(&mut self, id: u64) -> bool {
        if self.views.iter().any(|v| v.id == id) {
            self.active_view_id = Some(id);
            true
        } else {
            false
        }
    }

    /// Close a view by ID. Returns true if successful.
    /// If closing the active view, switches to adjacent view or None.
    pub(crate) fn close_view(&mut self, id: u64) -> bool {
        let Some(pos) = self.views.iter().position(|v| v.id == id) else {
            return false;
        };

        self.views.remove(pos);

        // If we closed the active view, switch to another
        if self.active_view_id == Some(id) {
            self.active_view_id = if self.views.is_empty() {
                None
            } else {
                // Switch to previous view, or first if we closed the first
                let new_pos = if pos > 0 { pos - 1 } else { 0 };
                self.views.get(new_pos).map(|v| v.id)
            };
        }

        true
    }

    /// Check if there are any open views.
    pub(crate) fn has_views(&self) -> bool {
        !self.views.is_empty()
    }

    /// Get the number of open views.
    pub(crate) fn view_count(&self) -> usize {
        self.views.len()
    }
}

// ---------------------------------------------------------------------------
// Thread-local storage
// ---------------------------------------------------------------------------

thread_local! {
    /// Global userland state.
    pub(crate) static STATE: RefCell<UserlandState> = RefCell::new(UserlandState::new());

    // --- Layer 1: Userland ---

    /// Thumbnail panel NSView (left side, shows view thumbnails).
    pub(crate) static THUMBNAIL_PANEL: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };

    /// Control bar NSView (bottom, URL input + status).
    pub(crate) static CONTROL_BAR_VIEW: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };

    /// Protocol selector button.
    pub(crate) static PROTOCOL_SELECTOR: RefCell<Option<Retained<NSButton>>> = const { RefCell::new(None) };

    /// Protocol separator label ("://").
    pub(crate) static PROTOCOL_SEPARATOR: RefCell<Option<Retained<NSTextField>>> = const { RefCell::new(None) };

    /// URL input field.
    pub(crate) static URL_INPUT: RefCell<Option<Retained<NSTextField>>> = const { RefCell::new(None) };

    /// URL input pill container (provides rounded background with padding).
    pub(crate) static URL_INPUT_CONTAINER: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };

    /// Back navigation button.
    pub(crate) static BACK_BUTTON: RefCell<Option<Retained<NSButton>>> = const { RefCell::new(None) };

    /// Forward navigation button.
    pub(crate) static FORWARD_BUTTON: RefCell<Option<Retained<NSButton>>> = const { RefCell::new(None) };

    /// Status panel (font size, colour mode) - legacy.
    pub(crate) static STATUS_PANEL: RefCell<Option<Retained<NSTextField>>> = const { RefCell::new(None) };

    /// New view button (+ button for creating views).
    pub(crate) static NEW_VIEW_BUTTON: RefCell<Option<Retained<NSButton>>> = const { RefCell::new(None) };

    // --- Layer 2: View Container ---

    /// View container NSView (holds the document scroll view as a card).
    pub(crate) static VIEW_CONTAINER: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };

    // --- Layer 3: Overlay ---

    /// Overlay NSView (floating controls at top).
    pub(crate) static OVERLAY_VIEW: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };

    /// Overlay title label.
    pub(crate) static OVERLAY_TITLE: RefCell<Option<Retained<NSTextField>>> = const { RefCell::new(None) };

    /// Overlay close button (X).
    pub(crate) static OVERLAY_CLOSE_BUTTON: RefCell<Option<Retained<NSButton>>> = const { RefCell::new(None) };

    /// Hamburger menu button (reveal userland).
    pub(crate) static MENU_BUTTON: RefCell<Option<Retained<NSButton>>> = const { RefCell::new(None) };

    /// Tab bar close button (X) - needs separate storage for proper action wiring.
    pub(crate) static TAB_CLOSE_BUTTON: RefCell<Option<Retained<NSButton>>> = const { RefCell::new(None) };

    /// Tab bar hamburger button (☰) - needs separate storage for proper action wiring.
    pub(crate) static TAB_HAMBURGER_BUTTON: RefCell<Option<Retained<NSButton>>> = const { RefCell::new(None) };

    // --- Legacy (to be removed) ---

    /// Side panel NSView (deprecated).
    #[allow(dead_code)]
    pub(crate) static SIDE_PANEL_VIEW: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };

    /// Tab bar view (deprecated, use OVERLAY_VIEW).
    pub(crate) static TAB_BAR_VIEW: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };

    /// Tab title label (deprecated, use OVERLAY_TITLE).
    pub(crate) static TAB_TITLE_LABEL: RefCell<Option<Retained<NSTextField>>> = const { RefCell::new(None) };
}

// ---------------------------------------------------------------------------
// Control Bar Creation
// ---------------------------------------------------------------------------

/// Create the control bar (floating bar in userland with URL input and navigation).
///
/// Layout: [Protocol ▼] [://] [URL input...] [←] [→] [☰]
/// - 96% window width, centered
/// - 4% from bottom (2% margin on each side)
/// - Dark background with fully rounded corners
pub(crate) fn create_control_bar(
    content_rect: NSRect,
    mtm: MainThreadMarker,
) -> (Retained<NSView>, Retained<NSTextField>, Retained<NSTextField>) {
    // Calculate bar dimensions
    let bar_width = content_rect.size.width * CONTROL_BAR_WIDTH_PERCENT;
    let bar_x = (content_rect.size.width - bar_width) / 2.0;
    let bar_y = content_rect.size.height * CONTROL_BAR_BOTTOM_PERCENT;

    let bar_frame = NSRect::new(
        NSPoint::new(bar_x, bar_y),
        NSSize::new(bar_width, CONTROL_BAR_HEIGHT),
    );
    let bar = NSView::initWithFrame(mtm.alloc(), bar_frame);

    // Dark background (slightly darker than userland surface 0.12)
    bar.setWantsLayer(true);
    if let Some(layer) = bar.layer() {
        set_layer_background_color(&layer, 0.08, 0.08, 0.08, 1.0);
        set_layer_corner_radius(&layer, CONTROL_BAR_RADIUS);
    }

    // Light text color for all elements
    let text_color = objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(0.9, 0.9, 0.9, 1.0);
    let dim_text_color = objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.3);

    // --- Left side elements ---

    // Protocol selector button
    let protocol_frame = NSRect::new(
        NSPoint::new(CONTROL_BAR_PADDING, (CONTROL_BAR_HEIGHT - 24.0) / 2.0),
        NSSize::new(PROTOCOL_SELECTOR_WIDTH, 24.0),
    );
    let protocol_button = NSButton::initWithFrame(mtm.alloc(), protocol_frame);
    protocol_button.setTitle(&objc2_foundation::NSString::from_str("▼ https"));
    protocol_button.setBordered(false);

    let proto_font = objc2_app_kit::NSFont::systemFontOfSize(13.0);
    unsafe {
        let _: () = objc2::msg_send![&protocol_button, setFont: &*proto_font];
        let _: () = objc2::msg_send![&protocol_button, setContentTintColor: &*text_color];
    }

    PROTOCOL_SELECTOR.with(|ps| *ps.borrow_mut() = Some(protocol_button.clone()));

    // "://" separator
    let sep_x = CONTROL_BAR_PADDING + PROTOCOL_SELECTOR_WIDTH;
    let separator_frame = NSRect::new(
        NSPoint::new(sep_x, (CONTROL_BAR_HEIGHT - 20.0) / 2.0),
        NSSize::new(24.0, 20.0),
    );
    let separator = NSTextField::initWithFrame(mtm.alloc(), separator_frame);
    separator.setBezeled(false);
    separator.setDrawsBackground(false);
    separator.setEditable(false);
    separator.setSelectable(false);
    separator.setTextColor(Some(&dim_text_color));
    let sep_font = objc2_app_kit::NSFont::systemFontOfSize(16.0);
    separator.setFont(Some(&sep_font));
    separator.setStringValue(&objc2_foundation::NSString::from_str("://"));

    PROTOCOL_SEPARATOR.with(|ps| *ps.borrow_mut() = Some(separator.clone()));

    // URL input field with rounded pill container for proper padding
    let input_x = sep_x + 24.0 + 8.0;  // Extra spacing after ://
    let right_buttons_width = NAV_BUTTON_WIDTH * 2.0 + MENU_BUTTON_WIDTH + CONTROL_BAR_PADDING * 2.0;
    let input_width = bar_width - input_x - right_buttons_width - 8.0;  // Margin on right
    let input_height = 26.0;
    let input_padding = INPUT_PADDING;  // Horizontal padding inside the pill (Chrome-style)

    // Create pill container (provides rounded background)
    let pill_frame = NSRect::new(
        NSPoint::new(input_x, (CONTROL_BAR_HEIGHT - input_height) / 2.0),
        NSSize::new(input_width, input_height),
    );
    let pill_container = NSView::initWithFrame(mtm.alloc(), pill_frame);

    // Style the pill container
    pill_container.setWantsLayer(true);
    if let Some(layer) = pill_container.layer() {
        set_layer_background_color(&layer, 0.15, 0.15, 0.15, 1.0);  // Slightly lighter than bar
        set_layer_corner_radius(&layer, input_height / 2.0);  // Fully rounded
    }

    // Text field is inset from container edges and vertically centred.
    // A 13pt system font needs ~20px; centre that within the 26px pill.
    let text_field_height = 20.0;
    let text_y = (input_height - text_field_height) / 2.0;
    let text_frame = NSRect::new(
        NSPoint::new(input_padding, text_y),
        NSSize::new(input_width - (input_padding * 2.0), text_field_height),
    );
    // Use PillTextField subclass — draws a rounded focus ring matching the pill container
    let url_input: Retained<NSTextField> = unsafe {
        let class = PillTextField::class();
        let alloc_obj: *mut objc2::runtime::AnyObject = objc2::msg_send![class, alloc];
        let obj: *mut NSTextField = objc2::msg_send![alloc_obj, initWithFrame: text_frame];
        Retained::from_raw(obj).unwrap()
    };

    url_input.setBezeled(false);
    url_input.setDrawsBackground(false);  // No background - container provides it
    url_input.setEditable(true);
    url_input.setSelectable(true);

    let placeholder = objc2_foundation::NSString::from_str("enter address...");
    unsafe {
        let _: () = objc2::msg_send![&url_input, setPlaceholderString: &*placeholder];
    }

    url_input.setTextColor(Some(&text_color));
    let input_font = objc2_app_kit::NSFont::systemFontOfSize(13.0);
    url_input.setFont(Some(&input_font));
    url_input.setStringValue(&objc2_foundation::NSString::from_str(""));

    // Truncate with ellipsis in the middle for long URLs
    unsafe {
        let cell: *mut objc2::runtime::AnyObject = objc2::msg_send![&url_input, cell];
        let _: () = objc2::msg_send![cell, setLineBreakMode: 5usize]; // NSLineBreakByTruncatingMiddle
    }

    // Text field stretches within container
    url_input.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable);

    // Add text field to pill container
    pill_container.addSubview(&url_input);

    // Pill container stretches with window
    pill_container.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable);

    URL_INPUT.with(|ui| *ui.borrow_mut() = Some(url_input.clone()));
    URL_INPUT_CONTAINER.with(|uc| *uc.borrow_mut() = Some(pill_container.clone()));

    // --- Right side elements ---

    // Back button (←)
    let back_x = bar_width - right_buttons_width + CONTROL_BAR_PADDING;
    let back_frame = NSRect::new(
        NSPoint::new(back_x, (CONTROL_BAR_HEIGHT - 24.0) / 2.0),
        NSSize::new(NAV_BUTTON_WIDTH, 24.0),
    );
    let back_button = NSButton::initWithFrame(mtm.alloc(), back_frame);
    back_button.setTitle(&objc2_foundation::NSString::from_str("←"));
    back_button.setBordered(false);

    let nav_font = objc2_app_kit::NSFont::systemFontOfSize(16.0);
    unsafe {
        let _: () = objc2::msg_send![&back_button, setFont: &*nav_font];
        let _: () = objc2::msg_send![&back_button, setContentTintColor: &*text_color];
    }
    back_button.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewMinXMargin);

    BACK_BUTTON.with(|bb| *bb.borrow_mut() = Some(back_button.clone()));

    // Forward button (→)
    let forward_x = back_x + NAV_BUTTON_WIDTH;
    let forward_frame = NSRect::new(
        NSPoint::new(forward_x, (CONTROL_BAR_HEIGHT - 24.0) / 2.0),
        NSSize::new(NAV_BUTTON_WIDTH, 24.0),
    );
    let forward_button = NSButton::initWithFrame(mtm.alloc(), forward_frame);
    forward_button.setTitle(&objc2_foundation::NSString::from_str("→"));
    forward_button.setBordered(false);

    unsafe {
        let _: () = objc2::msg_send![&forward_button, setFont: &*nav_font];
        let _: () = objc2::msg_send![&forward_button, setContentTintColor: &*text_color];
    }
    forward_button.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewMinXMargin);

    FORWARD_BUTTON.with(|fb| *fb.borrow_mut() = Some(forward_button.clone()));

    // Hamburger menu button (☰)
    let menu_x = forward_x + NAV_BUTTON_WIDTH;
    let menu_frame = NSRect::new(
        NSPoint::new(menu_x, (CONTROL_BAR_HEIGHT - 24.0) / 2.0),
        NSSize::new(MENU_BUTTON_WIDTH, 24.0),
    );
    let menu_button = NSButton::initWithFrame(mtm.alloc(), menu_frame);
    menu_button.setTitle(&objc2_foundation::NSString::from_str("☰"));
    menu_button.setBordered(false);

    unsafe {
        let _: () = objc2::msg_send![&menu_button, setFont: &*nav_font];
        let _: () = objc2::msg_send![&menu_button, setContentTintColor: &*text_color];
    }
    menu_button.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewMinXMargin);

    MENU_BUTTON.with(|mb| *mb.borrow_mut() = Some(menu_button.clone()));

    // Create a dummy status panel for API compatibility (hidden)
    let status_panel = NSTextField::initWithFrame(mtm.alloc(), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0)));
    status_panel.setHidden(true);
    STATUS_PANEL.with(|sp| *sp.borrow_mut() = Some(status_panel.clone()));

    // Add all elements to bar
    bar.addSubview(&protocol_button);
    bar.addSubview(&separator);
    bar.addSubview(&pill_container);  // Container holds url_input with padding
    bar.addSubview(&back_button);
    bar.addSubview(&forward_button);
    bar.addSubview(&menu_button);

    // Bar autoresizing: stay centered, stretch width
    bar.setAutoresizingMask(
        objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
            | objc2_app_kit::NSAutoresizingMaskOptions::ViewMaxYMargin,
    );

    (bar, url_input, status_panel)
}

/// Update the status panel text.
fn update_status_panel_text(panel: &NSTextField) {
    let scale = crate::document_renderer::font_scale();
    let mode = crate::COLOUR_MODE.with(|m| *m.borrow());

    let status_text = format!("{:.0}%  {}", scale * 100.0, mode.name());
    panel.setStringValue(&objc2_foundation::NSString::from_str(&status_text));
}

/// Refresh the status panel (call after font scale or colour mode changes).
pub(crate) fn refresh_status_panel() {
    STATUS_PANEL.with(|sp| {
        if let Some(panel) = sp.borrow().as_ref() {
            update_status_panel_text(panel);
        }
    });
}

/// Set the URL displayed in the URL input field.
pub(crate) fn set_url(url: &str) {
    URL_INPUT.with(|ui| {
        if let Some(input) = ui.borrow().as_ref() {
            input.setStringValue(&objc2_foundation::NSString::from_str(url));
        }
    });
}

/// Get the current URL from the input field.
#[allow(dead_code)]  // Available for future use
pub(crate) fn get_url() -> String {
    URL_INPUT.with(|ui| {
        ui.borrow()
            .as_ref()
            .map(|input| {
                input.stringValue().to_string()
            })
            .unwrap_or_default()
    })
}

// ---------------------------------------------------------------------------
// Side Panel
// ---------------------------------------------------------------------------

/// Create the side panel view.
pub(crate) fn create_side_panel(mtm: MainThreadMarker) -> Retained<NSView> {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(SIDE_PANEL_WIDTH, 400.0));
    let panel = NSView::initWithFrame(mtm.alloc(), frame);

    // Dark background
    panel.setWantsLayer(true);
    if let Some(layer) = panel.layer() {
        set_layer_background_color(&layer, 0.12, 0.12, 0.12, 1.0);
    }

    // Add tab labels (grey text, aligned to top)
    let tabs = ["Views", "Bookmarks", "History", "Settings"];

    for (i, name) in tabs.iter().enumerate() {
        let y_from_top = 40.0 + (i as f64 * 36.0);

        let label_frame = NSRect::new(
            NSPoint::new(20.0, frame.size.height - y_from_top - 24.0),
            NSSize::new(SIDE_PANEL_WIDTH - 40.0, 24.0),
        );
        let label = NSTextField::initWithFrame(mtm.alloc(), label_frame);
        label.setBezeled(false);
        label.setDrawsBackground(false);
        label.setEditable(false);
        label.setSelectable(false);

        // Grey text color
        let text_color = objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(0.6, 0.6, 0.6, 1.0);
        label.setTextColor(Some(&text_color));
        let font = objc2_app_kit::NSFont::systemFontOfSize(14.0);
        label.setFont(Some(&font));
        label.setStringValue(&objc2_foundation::NSString::from_str(name));

        // Keep label at top when panel resizes
        label.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewMinYMargin);

        panel.addSubview(&label);
    }

    SIDE_PANEL_VIEW.with(|sp| *sp.borrow_mut() = Some(panel.clone()));

    panel
}

// ---------------------------------------------------------------------------
// Tab Bar
// ---------------------------------------------------------------------------

/// Create the tab bar view (shown at bottom right when a view is open).
/// Contains: Title | Close (×) | Hamburger (☰)
pub(crate) fn create_tab_bar(content_rect: NSRect, mtm: MainThreadMarker) -> Retained<NSView> {
    let tab_width = 240.0;  // Wider to fit hamburger
    let frame = NSRect::new(
        NSPoint::new(
            content_rect.size.width - tab_width - TAB_BAR_PADDING,
            TAB_BAR_PADDING,  // Bottom right
        ),
        NSSize::new(tab_width, TAB_BAR_HEIGHT),
    );
    let tab_bar = NSView::initWithFrame(mtm.alloc(), frame);

    // Dark rounded background
    tab_bar.setWantsLayer(true);
    if let Some(layer) = tab_bar.layer() {
        set_layer_background_color(&layer, 0.15, 0.15, 0.15, 0.95);
        set_layer_corner_radius(&layer, 8.0);
    }

    // Light grey text color for all elements
    let text_color = objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(0.85, 0.85, 0.85, 1.0);

    // Title label (left side, truncated)
    let title_frame = NSRect::new(
        NSPoint::new(12.0, 8.0),
        NSSize::new(tab_width - 80.0, 20.0),  // Leave space for close + hamburger
    );
    let title_label = NSTextField::initWithFrame(mtm.alloc(), title_frame);
    title_label.setBezeled(false);
    title_label.setDrawsBackground(false);
    title_label.setEditable(false);
    title_label.setSelectable(false);
    title_label.setTextColor(Some(&text_color));
    let font = objc2_app_kit::NSFont::systemFontOfSize(13.0);
    title_label.setFont(Some(&font));
    title_label.setStringValue(&objc2_foundation::NSString::from_str(""));

    // Truncate with ellipsis
    unsafe {
        let cell: *mut objc2::runtime::AnyObject = objc2::msg_send![&title_label, cell];
        let _: () = objc2::msg_send![cell, setLineBreakMode: 4usize]; // NSLineBreakByTruncatingTail
    }

    // Store label reference
    TAB_TITLE_LABEL.with(|t| *t.borrow_mut() = Some(title_label.clone()));

    // Close button (×)
    let close_frame = NSRect::new(
        NSPoint::new(tab_width - 64.0, 6.0),
        NSSize::new(24.0, 24.0),
    );
    let close_button = NSButton::initWithFrame(mtm.alloc(), close_frame);
    close_button.setTitle(&objc2_foundation::NSString::from_str("×"));
    close_button.setBordered(false);

    let button_font = objc2_app_kit::NSFont::systemFontOfSize(18.0);
    unsafe {
        let _: () = objc2::msg_send![&close_button, setFont: &*button_font];
        let _: () = objc2::msg_send![&close_button, setContentTintColor: &*text_color];
        // Target/action will be set by main.rs after ActionHandler is created
    }

    // Store close button reference for action wiring
    TAB_CLOSE_BUTTON.with(|cb| *cb.borrow_mut() = Some(close_button.clone()));

    // Hamburger button (☰) - reveals userland
    let hamburger_frame = NSRect::new(
        NSPoint::new(tab_width - 32.0, 6.0),
        NSSize::new(24.0, 24.0),
    );
    let hamburger_button = NSButton::initWithFrame(mtm.alloc(), hamburger_frame);
    hamburger_button.setTitle(&objc2_foundation::NSString::from_str("☰"));
    hamburger_button.setBordered(false);

    let hamburger_font = objc2_app_kit::NSFont::systemFontOfSize(16.0);
    unsafe {
        let _: () = objc2::msg_send![&hamburger_button, setFont: &*hamburger_font];
        let _: () = objc2::msg_send![&hamburger_button, setContentTintColor: &*text_color];
        // Target/action will be set by main.rs after ActionHandler is created
    }

    // Store hamburger reference for action wiring (will be set by main.rs)
    TAB_HAMBURGER_BUTTON.with(|hb| *hb.borrow_mut() = Some(hamburger_button.clone()));

    tab_bar.addSubview(&title_label);
    tab_bar.addSubview(&close_button);
    tab_bar.addSubview(&hamburger_button);

    // Keep at bottom right when window resizes
    tab_bar.setAutoresizingMask(
        objc2_app_kit::NSAutoresizingMaskOptions::ViewMinXMargin
            | objc2_app_kit::NSAutoresizingMaskOptions::ViewMaxYMargin,
    );

    TAB_BAR_VIEW.with(|tv| *tv.borrow_mut() = Some(tab_bar.clone()));

    tab_bar
}

/// Update the tab bar title.
pub(crate) fn update_tab_title(title: &str) {
    TAB_TITLE_LABEL.with(|t| {
        if let Some(label) = t.borrow().as_ref() {
            let display_title = if title.len() > 25 {
                format!("{}...", &title[..22])
            } else {
                title.to_string()
            };
            label.setStringValue(&objc2_foundation::NSString::from_str(&display_title));
        }
    });
}

/// Show or hide the tab bar.
pub(crate) fn set_tab_bar_visible(visible: bool) {
    TAB_BAR_VIEW.with(|tv| {
        if let Some(tab_bar) = tv.borrow().as_ref() {
            tab_bar.setHidden(!visible);
        }
    });
}

// ---------------------------------------------------------------------------
// Side Panel Toggle
// ---------------------------------------------------------------------------

/// Check if userland is revealed (side panel visible).
pub(crate) fn is_side_panel_open() -> bool {
    STATE.with(|s| s.borrow().revealed)
}

/// Toggle userland reveal state (legacy name, calls toggle_reveal).
pub(crate) fn toggle_side_panel() {
    toggle_reveal();
}

/// Open the side panel with animation.
fn open_side_panel() {
    // Create side panel view if needed
    SIDE_PANEL_VIEW.with(|sp| {
        if sp.borrow().is_none() {
            if let Some(mtm) = MainThreadMarker::new() {
                let panel = create_side_panel(mtm);
                *sp.borrow_mut() = Some(panel);
            }
        }
    });

    // Add panel to window and animate
    crate::WINDOW.with(|w| {
        if let Some(window) = w.borrow().as_ref() {
            if let Some(content_view) = window.contentView() {
                SIDE_PANEL_VIEW.with(|sp| {
                    if let Some(panel) = sp.borrow().as_ref() {
                        let content_frame = content_view.frame();

                        // Start position: off-screen to the right
                        let start_frame = NSRect::new(
                            NSPoint::new(content_frame.size.width, CONTROL_BAR_HEIGHT),
                            NSSize::new(SIDE_PANEL_WIDTH, content_frame.size.height - CONTROL_BAR_HEIGHT),
                        );
                        // End position: visible on the right
                        let end_frame = NSRect::new(
                            NSPoint::new(content_frame.size.width - SIDE_PANEL_WIDTH, CONTROL_BAR_HEIGHT),
                            NSSize::new(SIDE_PANEL_WIDTH, content_frame.size.height - CONTROL_BAR_HEIGHT),
                        );

                        panel.setFrame(start_frame);
                        panel.setHidden(false);

                        if unsafe { panel.superview() }.is_none() {
                            content_view.addSubview(panel);
                        }

                        animate_view_frame(panel, end_frame);
                    }
                });
            }
        }
    });

    // Shrink scroll view (animated)
    resize_scroll_view_for_panel(true);
}

/// Close the side panel with animation.
fn close_side_panel() {
    // Restore scroll view size first
    resize_scroll_view_for_panel(false);

    // Animate panel sliding out
    crate::WINDOW.with(|w| {
        if let Some(window) = w.borrow().as_ref() {
            if let Some(content_view) = window.contentView() {
                SIDE_PANEL_VIEW.with(|sp| {
                    if let Some(panel) = sp.borrow().as_ref() {
                        let content_frame = content_view.frame();

                        let end_frame = NSRect::new(
                            NSPoint::new(content_frame.size.width, CONTROL_BAR_HEIGHT),
                            NSSize::new(SIDE_PANEL_WIDTH, content_frame.size.height - CONTROL_BAR_HEIGHT),
                        );

                        animate_view_frame(panel, end_frame);
                    }
                });
            }
        }
    });
}

/// Resize the scroll view when side panel opens/closes.
fn resize_scroll_view_for_panel(panel_open: bool) {
    crate::WINDOW.with(|w| {
        if let Some(window) = w.borrow().as_ref() {
            if let Some(content_view) = window.contentView() {
                let content_frame = content_view.frame();

                crate::SCROLL_VIEW.with(|sv| {
                    if let Some(scroll_view) = sv.borrow().as_ref() {
                        let (new_frame, corner_radius) = if panel_open {
                            let inset = CARD_INSET;
                            // Card on the RIGHT, thumbnails on the LEFT
                            (
                                NSRect::new(
                                    NSPoint::new(THUMBNAIL_PANEL_WIDTH + inset, CONTROL_BAR_HEIGHT + inset),
                                    NSSize::new(
                                        content_frame.size.width - THUMBNAIL_PANEL_WIDTH - inset * 2.0,
                                        content_frame.size.height - CONTROL_BAR_HEIGHT - inset * 2.0,
                                    ),
                                ),
                                CARD_CORNER_RADIUS,
                            )
                        } else {
                            (
                                NSRect::new(
                                    NSPoint::new(0.0, CONTROL_BAR_HEIGHT),
                                    NSSize::new(
                                        content_frame.size.width,
                                        content_frame.size.height - CONTROL_BAR_HEIGHT,
                                    ),
                                ),
                                0.0,
                            )
                        };

                        animate_view_frame(scroll_view, new_frame);

                        scroll_view.setWantsLayer(true);
                        if let Some(layer) = scroll_view.layer() {
                            animate_layer_corner_radius(&layer, corner_radius);
                            layer.setMasksToBounds(panel_open);
                        }
                    }
                });
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Userland Visibility Toggle
// ---------------------------------------------------------------------------

/// Toggle visibility of all userland elements (distraction-free mode).
pub(crate) fn toggle_userland_visibility() {
    let becoming_visible = STATE.with(|s| {
        let mut state = s.borrow_mut();
        state.overlay_visible = !state.overlay_visible;
        state.overlay_visible
    });

    // Toggle control bar
    CONTROL_BAR_VIEW.with(|cb| {
        if let Some(bar) = cb.borrow().as_ref() {
            bar.setHidden(!becoming_visible);
        }
    });

    // If hiding overlay, also hide the side panel (userland)
    if !becoming_visible {
        STATE.with(|s| {
            let mut state = s.borrow_mut();
            if state.revealed {
                state.revealed = false;
                state.animating = true;
            }
        });
        SIDE_PANEL_VIEW.with(|sp| {
            if let Some(panel) = sp.borrow().as_ref() {
                panel.setHidden(true);
            }
        });
    }

    // Toggle tab bar (overlay)
    let has_views = STATE.with(|s| s.borrow().has_views());
    if has_views {
        set_tab_bar_visible(becoming_visible);
    }

    // Resize scroll view to fill space when overlay is hidden
    resize_scroll_view_for_userland(becoming_visible);
}

/// Check if overlay is visible (control bar, tab bar).
#[allow(dead_code)]  // Available for future use
pub(crate) fn is_userland_visible() -> bool {
    STATE.with(|s| s.borrow().overlay_visible)
}

/// Resize scroll view based on userland visibility.
fn resize_scroll_view_for_userland(userland_visible: bool) {
    crate::WINDOW.with(|w| {
        if let Some(window) = w.borrow().as_ref() {
            if let Some(content_view) = window.contentView() {
                let content_frame = content_view.frame();

                crate::SCROLL_VIEW.with(|sv| {
                    if let Some(scroll_view) = sv.borrow().as_ref() {
                        let new_frame = if userland_visible {
                            // Normal position above control bar
                            NSRect::new(
                                NSPoint::new(0.0, CONTROL_BAR_HEIGHT),
                                NSSize::new(
                                    content_frame.size.width,
                                    content_frame.size.height - CONTROL_BAR_HEIGHT,
                                ),
                            )
                        } else {
                            // Fill entire window
                            NSRect::new(
                                NSPoint::new(0.0, 0.0),
                                NSSize::new(content_frame.size.width, content_frame.size.height),
                            )
                        };

                        animate_view_frame(scroll_view, new_frame);
                    }
                });
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Animation Helpers
// ---------------------------------------------------------------------------

/// Set a CALayer's background color via raw message send.
fn set_layer_background_color(layer: &CALayer, r: f64, g: f64, b: f64, a: f64) {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGColorCreateGenericRGB(red: f64, green: f64, blue: f64, alpha: f64) -> *mut std::ffi::c_void;
    }

    #[link(name = "objc", kind = "dylib")]
    extern "C" {
        fn objc_msgSend(receiver: *mut std::ffi::c_void, sel: *const std::ffi::c_void, ...);
    }

    unsafe {
        let cg_color = CGColorCreateGenericRGB(r, g, b, a);
        let layer_ptr = layer as *const _ as *mut std::ffi::c_void;
        let sel = objc2::sel!(setBackgroundColor:);
        let sel_ptr: *const std::ffi::c_void = std::mem::transmute(sel);
        objc_msgSend(layer_ptr, sel_ptr, cg_color);
    }
}

/// Set a CALayer's corner radius via raw message send.
fn set_layer_corner_radius(layer: &CALayer, radius: f64) {
    #[link(name = "objc", kind = "dylib")]
    extern "C" {
        fn objc_msgSend(receiver: *mut std::ffi::c_void, sel: *const std::ffi::c_void, ...);
    }

    unsafe {
        let layer_ptr = layer as *const _ as *mut std::ffi::c_void;
        let sel = objc2::sel!(setCornerRadius:);
        let sel_ptr: *const std::ffi::c_void = std::mem::transmute(sel);
        let func: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, f64) =
            std::mem::transmute(objc_msgSend as *const ());
        func(layer_ptr, sel_ptr, radius);
    }
}

/// Animate a view's frame using NSAnimationContext.
pub(crate) fn animate_view_frame(view: &NSView, new_frame: NSRect) {
    #[link(name = "objc", kind = "dylib")]
    extern "C" {
        fn objc_msgSend(receiver: *mut std::ffi::c_void, sel: *const std::ffi::c_void, ...);
    }

    unsafe {
        let context_class = objc2::class!(NSAnimationContext);
        let context_class_ptr = context_class as *const _ as *mut std::ffi::c_void;

        // beginGrouping
        let sel_begin = objc2::sel!(beginGrouping);
        let sel_begin_ptr: *const std::ffi::c_void = std::mem::transmute(sel_begin);
        objc_msgSend(context_class_ptr, sel_begin_ptr);

        // Get current context
        let sel_current = objc2::sel!(currentContext);
        let sel_current_ptr: *const std::ffi::c_void = std::mem::transmute(sel_current);
        let func_get: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void) -> *mut std::ffi::c_void =
            std::mem::transmute(objc_msgSend as *const ());
        let context = func_get(context_class_ptr, sel_current_ptr);

        // Set duration
        let sel_duration = objc2::sel!(setDuration:);
        let sel_duration_ptr: *const std::ffi::c_void = std::mem::transmute(sel_duration);
        let func_duration: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, f64) =
            std::mem::transmute(objc_msgSend as *const ());
        func_duration(context, sel_duration_ptr, ANIMATION_DURATION);

        // Set timing function (ease-out)
        let timing_class = objc2::class!(CAMediaTimingFunction);
        let timing_class_ptr = timing_class as *const _ as *mut std::ffi::c_void;
        let ease_name = objc2_foundation::NSString::from_str("easeInEaseOut");
        let sel_func_name = objc2::sel!(functionWithName:);
        let sel_func_ptr: *const std::ffi::c_void = std::mem::transmute(sel_func_name);
        let func_timing: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, *mut std::ffi::c_void) -> *mut std::ffi::c_void =
            std::mem::transmute(objc_msgSend as *const ());
        let timing_function = func_timing(timing_class_ptr, sel_func_ptr, &*ease_name as *const _ as *mut _);

        let sel_set_timing = objc2::sel!(setTimingFunction:);
        let sel_set_timing_ptr: *const std::ffi::c_void = std::mem::transmute(sel_set_timing);
        let func_set_timing: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, *mut std::ffi::c_void) =
            std::mem::transmute(objc_msgSend as *const ());
        func_set_timing(context, sel_set_timing_ptr, timing_function);

        // Get animator proxy from view
        let sel_animator = objc2::sel!(animator);
        let sel_animator_ptr: *const std::ffi::c_void = std::mem::transmute(sel_animator);
        let view_ptr = view as *const _ as *mut std::ffi::c_void;
        let animator = func_get(view_ptr, sel_animator_ptr);

        // Set frame on animator
        let sel_set_frame = objc2::sel!(setFrame:);
        let sel_set_frame_ptr: *const std::ffi::c_void = std::mem::transmute(sel_set_frame);
        let func_set_frame: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, NSRect) =
            std::mem::transmute(objc_msgSend as *const ());
        func_set_frame(animator, sel_set_frame_ptr, new_frame);

        // End grouping
        let sel_end = objc2::sel!(endGrouping);
        let sel_end_ptr: *const std::ffi::c_void = std::mem::transmute(sel_end);
        objc_msgSend(context_class_ptr, sel_end_ptr);
    }
}

/// Animate a layer's corner radius.
pub(crate) fn animate_layer_corner_radius(layer: &CALayer, radius: f64) {
    #[link(name = "objc", kind = "dylib")]
    extern "C" {
        fn objc_msgSend(receiver: *mut std::ffi::c_void, sel: *const std::ffi::c_void, ...);
    }

    unsafe {
        let layer_ptr = layer as *const _ as *mut std::ffi::c_void;

        // Use CABasicAnimation for smooth corner radius animation
        let anim_class = objc2::class!(CABasicAnimation);
        let anim_class_ptr = anim_class as *const _ as *mut std::ffi::c_void;

        let key_path = objc2_foundation::NSString::from_str("cornerRadius");
        let sel_anim = objc2::sel!(animationWithKeyPath:);
        let sel_anim_ptr: *const std::ffi::c_void = std::mem::transmute(sel_anim);
        let func_anim: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, *mut std::ffi::c_void) -> *mut std::ffi::c_void =
            std::mem::transmute(objc_msgSend as *const ());
        let animation = func_anim(anim_class_ptr, sel_anim_ptr, &*key_path as *const _ as *mut _);

        // Set to value
        let sel_set_to = objc2::sel!(setToValue:);
        let sel_set_to_ptr: *const std::ffi::c_void = std::mem::transmute(sel_set_to);
        let to_value = objc2_foundation::NSNumber::new_f64(radius);
        let func_set_to: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, *mut std::ffi::c_void) =
            std::mem::transmute(objc_msgSend as *const ());
        func_set_to(animation, sel_set_to_ptr, &*to_value as *const _ as *mut _);

        // Set duration
        let sel_duration = objc2::sel!(setDuration:);
        let sel_duration_ptr: *const std::ffi::c_void = std::mem::transmute(sel_duration);
        let func_duration: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, f64) =
            std::mem::transmute(objc_msgSend as *const ());
        func_duration(animation, sel_duration_ptr, ANIMATION_DURATION);

        // Add animation to layer
        let sel_add = objc2::sel!(addAnimation:forKey:);
        let sel_add_ptr: *const std::ffi::c_void = std::mem::transmute(sel_add);
        let anim_key = objc2_foundation::NSString::from_str("cornerRadius");
        let func_add: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, *mut std::ffi::c_void, *mut std::ffi::c_void) =
            std::mem::transmute(objc_msgSend as *const ());
        func_add(layer_ptr, sel_add_ptr, animation, &*anim_key as *const _ as *mut _);

        // Set the model value
        let sel_set_radius = objc2::sel!(setCornerRadius:);
        let sel_set_radius_ptr: *const std::ffi::c_void = std::mem::transmute(sel_set_radius);
        let func_set_radius: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, f64) =
            std::mem::transmute(objc_msgSend as *const ());
        func_set_radius(layer_ptr, sel_set_radius_ptr, radius);
    }
}

// ---------------------------------------------------------------------------
// Thumbnail Panel
// ---------------------------------------------------------------------------

/// Create the thumbnail panel (LEFT side, shows view thumbnails).
pub(crate) fn create_thumbnail_panel(content_rect: NSRect, mtm: MainThreadMarker) -> Retained<NSView> {
    let panel_frame = NSRect::new(
        NSPoint::new(0.0, CONTROL_BAR_HEIGHT),
        NSSize::new(THUMBNAIL_PANEL_WIDTH, content_rect.size.height - CONTROL_BAR_HEIGHT),
    );
    let panel = NSView::initWithFrame(mtm.alloc(), panel_frame);

    // Same dark background as userland surface
    panel.setWantsLayer(true);
    if let Some(layer) = panel.layer() {
        set_layer_background_color(&layer, 0.12, 0.12, 0.12, 1.0);
    }

    // Autoresizing: fixed width, stretch height, stay on left
    panel.setAutoresizingMask(
        objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable
            | objc2_app_kit::NSAutoresizingMaskOptions::ViewMaxXMargin,
    );

    THUMBNAIL_PANEL.with(|tp| *tp.borrow_mut() = Some(panel.clone()));

    panel
}

/// Create a thumbnail view for a single document view.
#[allow(dead_code)]  // Will be used when adding multi-view support
pub(crate) fn create_thumbnail(view_state: &ViewState, index: usize, mtm: MainThreadMarker) -> Retained<NSView> {
    let y_offset = THUMBNAIL_PADDING + (index as f64) * (THUMBNAIL_HEIGHT + THUMBNAIL_SPACING);

    let thumb_frame = NSRect::new(
        NSPoint::new(
            (THUMBNAIL_PANEL_WIDTH - THUMBNAIL_WIDTH) / 2.0,
            y_offset,
        ),
        NSSize::new(THUMBNAIL_WIDTH, THUMBNAIL_HEIGHT),
    );
    let thumb = NSView::initWithFrame(mtm.alloc(), thumb_frame);

    // Dark rounded background
    thumb.setWantsLayer(true);
    if let Some(layer) = thumb.layer() {
        // Slightly lighter than panel background
        set_layer_background_color(&layer, 0.18, 0.18, 0.18, 1.0);
        set_layer_corner_radius(&layer, THUMBNAIL_RADIUS);
    }

    // Add title label
    let label_frame = NSRect::new(
        NSPoint::new(8.0, 8.0),
        NSSize::new(THUMBNAIL_WIDTH - 16.0, 20.0),
    );
    let label = NSTextField::initWithFrame(mtm.alloc(), label_frame);
    label.setBezeled(false);
    label.setDrawsBackground(false);
    label.setEditable(false);
    label.setSelectable(false);

    let text_color = objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(0.8, 0.8, 0.8, 1.0);
    label.setTextColor(Some(&text_color));
    let font = objc2_app_kit::NSFont::systemFontOfSize(11.0);
    label.setFont(Some(&font));

    // Use title or URL as label
    let display_text = if !view_state.title.is_empty() {
        view_state.title.clone()
    } else if !view_state.url.is_empty() {
        view_state.url.clone()
    } else {
        "New View".to_string()
    };
    label.setStringValue(&objc2_foundation::NSString::from_str(&display_text));

    // Truncate with ellipsis
    unsafe {
        let cell: *mut objc2::runtime::AnyObject = objc2::msg_send![&label, cell];
        let _: () = objc2::msg_send![cell, setLineBreakMode: 4usize];
    }

    thumb.addSubview(&label);

    thumb
}

/// Update the thumbnail panel to show current views.
pub(crate) fn update_thumbnail_panel() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };

    THUMBNAIL_PANEL.with(|tp| {
        if let Some(panel) = tp.borrow().as_ref() {
            // Remove existing subviews
            for subview in panel.subviews().to_vec() {
                subview.removeFromSuperview();
            }

            // Get current views
            let views = STATE.with(|s| s.borrow().views.clone());
            let active_id = STATE.with(|s| s.borrow().active_view_id);

            // Add "+" button at top - this is a real NSButton
            let add_button_frame = NSRect::new(
                NSPoint::new(
                    (THUMBNAIL_PANEL_WIDTH - THUMBNAIL_WIDTH) / 2.0,
                    THUMBNAIL_PADDING,
                ),
                NSSize::new(THUMBNAIL_WIDTH, THUMBNAIL_HEIGHT),
            );
            let add_button = NSButton::initWithFrame(mtm.alloc(), add_button_frame);
            add_button.setTitle(&objc2_foundation::NSString::from_str("+"));
            add_button.setBordered(false);

            // Style the button
            let plus_font = objc2_app_kit::NSFont::systemFontOfSize(32.0);
            unsafe {
                let _: () = objc2::msg_send![&add_button, setFont: &*plus_font];
            }

            // Dark rounded background
            add_button.setWantsLayer(true);
            if let Some(layer) = add_button.layer() {
                set_layer_background_color(&layer, 0.18, 0.18, 0.18, 1.0);
                set_layer_corner_radius(&layer, THUMBNAIL_RADIUS);
            }

            // Light text color
            let plus_color = objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(0.5, 0.5, 0.5, 1.0);
            unsafe {
                let _: () = objc2::msg_send![&add_button, setContentTintColor: &*plus_color];
            }

            // Store reference for action wiring
            NEW_VIEW_BUTTON.with(|b| *b.borrow_mut() = Some(add_button.clone()));

            panel.addSubview(&add_button);

            // Add thumbnails for each view
            for (i, view) in views.iter().enumerate() {
                let thumb = create_thumbnail(view, i + 1, mtm); // +1 to skip the add button position

                // Highlight active view
                if Some(view.id) == active_id {
                    if let Some(layer) = thumb.layer() {
                        // Brighter background for active
                        set_layer_background_color(&layer, 0.25, 0.25, 0.25, 1.0);
                    }
                }

                panel.addSubview(&thumb);
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Overlay (Tab Bar)
// ---------------------------------------------------------------------------

/// Create the overlay panel (floating controls at top right).
pub(crate) fn create_overlay(content_rect: NSRect, mtm: MainThreadMarker) -> Retained<NSView> {
    let frame = NSRect::new(
        NSPoint::new(
            content_rect.size.width - OVERLAY_WIDTH - OVERLAY_PADDING,
            content_rect.size.height - OVERLAY_HEIGHT - OVERLAY_PADDING,
        ),
        NSSize::new(OVERLAY_WIDTH, OVERLAY_HEIGHT),
    );
    let overlay = NSView::initWithFrame(mtm.alloc(), frame);

    // Dark semi-transparent background
    overlay.setWantsLayer(true);
    if let Some(layer) = overlay.layer() {
        set_layer_background_color(&layer, 0.15, 0.15, 0.15, 0.95);
        set_layer_corner_radius(&layer, 8.0);
    }

    // Title label
    let title_frame = NSRect::new(
        NSPoint::new(12.0, 8.0),
        NSSize::new(OVERLAY_WIDTH - 44.0, 20.0),
    );
    let title_label = NSTextField::initWithFrame(mtm.alloc(), title_frame);
    title_label.setBezeled(false);
    title_label.setDrawsBackground(false);
    title_label.setEditable(false);
    title_label.setSelectable(false);

    let text_color = objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(0.85, 0.85, 0.85, 1.0);
    title_label.setTextColor(Some(&text_color));
    let font = objc2_app_kit::NSFont::systemFontOfSize(13.0);
    title_label.setFont(Some(&font));
    title_label.setStringValue(&objc2_foundation::NSString::from_str(""));

    // Truncate with ellipsis
    unsafe {
        let cell: *mut objc2::runtime::AnyObject = objc2::msg_send![&title_label, cell];
        let _: () = objc2::msg_send![cell, setLineBreakMode: 4usize];
    }

    OVERLAY_TITLE.with(|t| *t.borrow_mut() = Some(title_label.clone()));

    // Close button
    let close_frame = NSRect::new(
        NSPoint::new(OVERLAY_WIDTH - 32.0, 6.0),
        NSSize::new(24.0, 24.0),
    );
    let close_button = NSButton::initWithFrame(mtm.alloc(), close_frame);
    close_button.setTitle(&objc2_foundation::NSString::from_str("×"));
    close_button.setBordered(false);

    let close_font = objc2_app_kit::NSFont::systemFontOfSize(18.0);
    unsafe {
        let _: () = objc2::msg_send![&close_button, setFont: &*close_font];
        let _: () = objc2::msg_send![&close_button, setContentTintColor: &*text_color];
        close_button.setTarget(Some(&close_button));
        close_button.setAction(Some(objc2::sel!(closeCurrentView)));
    }

    OVERLAY_CLOSE_BUTTON.with(|cb| *cb.borrow_mut() = Some(close_button.clone()));

    overlay.addSubview(&title_label);
    overlay.addSubview(&close_button);

    // Keep at top right when window resizes
    overlay.setAutoresizingMask(
        objc2_app_kit::NSAutoresizingMaskOptions::ViewMinXMargin
            | objc2_app_kit::NSAutoresizingMaskOptions::ViewMinYMargin,
    );

    OVERLAY_VIEW.with(|ov| *ov.borrow_mut() = Some(overlay.clone()));

    overlay
}

/// Update the overlay title.
pub(crate) fn update_overlay_title(title: &str) {
    OVERLAY_TITLE.with(|t| {
        if let Some(label) = t.borrow().as_ref() {
            let display_title = if title.len() > 25 {
                format!("{}...", &title[..22])
            } else {
                title.to_string()
            };
            label.setStringValue(&objc2_foundation::NSString::from_str(&display_title));
        }
    });
    // Also update legacy tab bar for compatibility
    update_tab_title(title);
}

/// Show or hide the overlay.
pub(crate) fn set_overlay_visible(visible: bool) {
    OVERLAY_VIEW.with(|ov| {
        if let Some(overlay) = ov.borrow().as_ref() {
            overlay.setHidden(!visible);
        }
    });
    // Also update legacy tab bar
    set_tab_bar_visible(visible);
}

// ---------------------------------------------------------------------------
// Reveal Animation (New Architecture)
// ---------------------------------------------------------------------------

/// Animate revealing the userland (view becomes a card, thumbnail panel visible).
pub(crate) fn animate_reveal() {
    crate::WINDOW.with(|w| {
        if let Some(window) = w.borrow().as_ref() {
            if let Some(content_view) = window.contentView() {
                let content_frame = content_view.frame();

                // Show userland elements first (so animation reveals them)
                CONTROL_BAR_VIEW.with(|cb| {
                    if let Some(bar) = cb.borrow().as_ref() {
                        bar.setHidden(false);
                    }
                });
                THUMBNAIL_PANEL.with(|tp| {
                    if let Some(panel) = tp.borrow().as_ref() {
                        panel.setHidden(false);
                    }
                });

                // Animate scroll view to card position (on the RIGHT, thumbnails on left)
                crate::SCROLL_VIEW.with(|sv| {
                    if let Some(scroll_view) = sv.borrow().as_ref() {
                        let card_frame = NSRect::new(
                            NSPoint::new(
                                THUMBNAIL_PANEL_WIDTH + CARD_INSET,
                                CONTROL_BAR_HEIGHT + CARD_INSET,
                            ),
                            NSSize::new(
                                content_frame.size.width - THUMBNAIL_PANEL_WIDTH - CARD_INSET * 2.0,
                                content_frame.size.height - CONTROL_BAR_HEIGHT - CARD_INSET * 2.0,
                            ),
                        );

                        animate_view_frame(scroll_view, card_frame);

                        // Add rounded corners
                        scroll_view.setWantsLayer(true);
                        if let Some(layer) = scroll_view.layer() {
                            animate_layer_corner_radius(&layer, CARD_CORNER_RADIUS);
                            layer.setMasksToBounds(true);
                        }
                    }
                });

                // Update thumbnails
                update_thumbnail_panel();
            }
        }
    });
}

/// Animate hiding the userland (view fills entire window, covering userland).
pub(crate) fn animate_hide() {
    crate::WINDOW.with(|w| {
        if let Some(window) = w.borrow().as_ref() {
            if let Some(content_view) = window.contentView() {
                let content_frame = content_view.frame();

                // Animate scroll view to fill entire window (covers userland)
                crate::SCROLL_VIEW.with(|sv| {
                    if let Some(scroll_view) = sv.borrow().as_ref() {
                        let full_frame = NSRect::new(
                            NSPoint::new(0.0, 0.0),
                            NSSize::new(content_frame.size.width, content_frame.size.height),
                        );

                        animate_view_frame(scroll_view, full_frame);

                        // Remove rounded corners
                        if let Some(layer) = scroll_view.layer() {
                            animate_layer_corner_radius(&layer, 0.0);
                            layer.setMasksToBounds(false);
                        }
                    }
                });

                // Hide userland elements after animation completes
                // For now, just hide them - later we can delay this
                THUMBNAIL_PANEL.with(|tp| {
                    if let Some(panel) = tp.borrow().as_ref() {
                        panel.setHidden(true);
                    }
                });
            }
        }
    });
}

/// Toggle reveal state with animation.
pub(crate) fn toggle_reveal() {
    let revealing = STATE.with(|s| {
        let mut state = s.borrow_mut();
        state.toggle_revealed();
        state.revealed
    });

    if revealing {
        animate_reveal();
    } else {
        animate_hide();
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_userland_state_default() {
        let state = UserlandState::new();
        assert!(state.revealed);  // Start revealed when no views
        assert!(state.overlay_visible);
        assert!(state.views.is_empty());
        assert!(state.active_view_id.is_none());
    }

    #[test]
    fn test_create_view() {
        let mut state = UserlandState::new();
        let id = state.create_view();
        assert_eq!(id, 1);
        assert_eq!(state.view_count(), 1);
        assert_eq!(state.active_view_id, Some(1));
    }

    #[test]
    fn test_create_multiple_views() {
        let mut state = UserlandState::new();
        let id1 = state.create_view();
        let id2 = state.create_view();
        let id3 = state.create_view();

        assert_eq!(id1, 1);
        assert_eq!(id2, 2);
        assert_eq!(id3, 3);
        assert_eq!(state.view_count(), 3);
        assert_eq!(state.active_view_id, Some(3)); // Latest is active
    }

    #[test]
    fn test_switch_view() {
        let mut state = UserlandState::new();
        let id1 = state.create_view();
        let _id2 = state.create_view();

        assert!(state.switch_to_view(id1));
        assert_eq!(state.active_view_id, Some(id1));

        assert!(!state.switch_to_view(999)); // Non-existent
    }

    #[test]
    fn test_close_view() {
        let mut state = UserlandState::new();
        let id1 = state.create_view();
        let id2 = state.create_view();

        // Close active view, should switch to previous
        assert!(state.close_view(id2));
        assert_eq!(state.view_count(), 1);
        assert_eq!(state.active_view_id, Some(id1));

        // Close last view
        assert!(state.close_view(id1));
        assert_eq!(state.view_count(), 0);
        assert!(state.active_view_id.is_none());
    }

    #[test]
    fn test_toggle_revealed() {
        let mut state = UserlandState::new();
        assert!(state.revealed);

        state.toggle_revealed();
        assert!(!state.revealed);
        assert!(state.animating);

        state.animating = false;  // Reset for next toggle
        state.toggle_revealed();
        assert!(state.revealed);
    }

    #[test]
    fn test_reveal_hide() {
        let mut state = UserlandState::new();
        state.revealed = false;
        state.animating = false;

        state.reveal();
        assert!(state.revealed);
        assert!(state.animating);

        state.animating = false;
        state.hide();
        assert!(!state.revealed);
        assert!(state.animating);
    }

    #[test]
    fn test_view_with_url() {
        let mut state = UserlandState::new();
        let id = state.create_view_with_url("https://example.com");

        let view = state.active_view().unwrap();
        assert_eq!(view.id, id);
        assert_eq!(view.url, "https://example.com");
    }
}
