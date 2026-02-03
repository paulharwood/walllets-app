//! Native macOS reader using AppKit.
//!
//! Uses NSWindow + NSTextView for document rendering with full native text
//! layout, accessibility, and scroll physics.

mod colour;
mod document_renderer;
mod keyboard;
mod protocols;

pub(crate) use colour::{ColourMode, ColourPalette};

use std::cell::RefCell;
use std::sync::mpsc;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, ClassType, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSBackingStoreType,
    NSScrollView, NSTextField, NSTextView, NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask,
};

use crate::keyboard::ReaderTextView;
use objc2_foundation::{
    ns_string, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize,
};
use wallets_core::{Document, ViewToolkit};

/// Anti-aliasing mode for text rendering comparison
#[derive(Clone, Copy, Debug)]
pub(crate) enum AAMode {
    /// Default macOS text rendering
    Default,
    /// Disable font smoothing (sharper but potentially jagged)
    NoSmoothing,
    /// Disable all anti-aliasing (aliased/pixelated)
    NoAA,
}

// Store AA mode globally
thread_local! {
    static AA_MODE: std::cell::Cell<AAMode> = const { std::cell::Cell::new(AAMode::Default) };
}

// ---------------------------------------------------------------------------
// Embedded fonts (ET Book)
// ---------------------------------------------------------------------------

const ET_BOOK_ROMAN: &[u8] = include_bytes!("../fonts/et-book-roman-line-figures.otf");
const ET_BOOK_BOLD: &[u8] = include_bytes!("../fonts/et-book-bold-line-figures.otf");
const ET_BOOK_ITALIC: &[u8] = include_bytes!("../fonts/et-book-display-italic-old-style-figures.otf");

/// Max content width (Tufte style narrow column)
const MAX_CONTENT_WIDTH: f64 = 580.0;

// Margin on each side of the text
const TEXT_INSET: f64 = 80.0;

// ---------------------------------------------------------------------------
// Userland bar constants
// ---------------------------------------------------------------------------

/// Height of the userland bar at bottom of window
const USERLAND_BAR_HEIGHT: f64 = 28.0;
/// Padding inside the userland bar
const USERLAND_BAR_PADDING: f64 = 8.0;
/// Width reserved for status panel on the right
const STATUS_PANEL_WIDTH: f64 = 200.0;
/// Width of hamburger button
const HAMBURGER_BUTTON_WIDTH: f64 = 32.0;
/// Width of drawer panel when open
const DRAWER_WIDTH: f64 = 250.0;

// Store window globally to prevent deallocation
thread_local! {
    static WINDOW: RefCell<Option<Retained<NSWindow>>> = const { RefCell::new(None) };
    static TEXT_VIEW: RefCell<Option<Retained<ReaderTextView>>> = const { RefCell::new(None) };
    static WINDOW_DELEGATE: RefCell<Option<Retained<WindowDelegate>>> = const { RefCell::new(None) };
    /// Heading positions for keyboard navigation.
    static HEADINGS: RefCell<Vec<document_renderer::HeadingPosition>> = const { RefCell::new(Vec::new()) };
    /// Current focused heading index (for H/L navigation).
    static FOCUSED_HEADING: RefCell<Option<usize>> = const { RefCell::new(None) };
    /// Current colour mode.
    static COLOUR_MODE: RefCell<ColourMode> = const { RefCell::new(ColourMode::Light) };
    /// Current document (for re-rendering on mode change).
    static CURRENT_DOCUMENT: RefCell<Option<wallets_core::Document>> = const { RefCell::new(None) };
    /// URL display field (Userland).
    static USER_INPUT: RefCell<Option<Retained<objc2_app_kit::NSTextField>>> = const { RefCell::new(None) };
    /// Status panel showing codes, font size, colour mode (Userland).
    static STATUS_PANEL: RefCell<Option<Retained<objc2_app_kit::NSTextField>>> = const { RefCell::new(None) };
    /// Current URL being displayed.
    static CURRENT_URL: RefCell<String> = const { RefCell::new(String::new()) };
    /// Navigation history (list of visited URLs).
    static HISTORY: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Current position in history (index into HISTORY).
    static HISTORY_INDEX: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Drawer open state.
    static DRAWER_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Drawer view.
    static DRAWER_VIEW: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };
    /// Hamburger button.
    static HAMBURGER_BUTTON: RefCell<Option<Retained<objc2_app_kit::NSButton>>> = const { RefCell::new(None) };
    /// Top fade gradient view.
    static TOP_FADE_VIEW: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };
}

// Store registered CGFonts for direct CTFont creation
use std::sync::OnceLock;

// Wrapper to make CGFont pointer Send+Sync (CGFonts are thread-safe)
#[derive(Clone, Copy)]
struct CGFontPtr(*mut std::ffi::c_void);
unsafe impl Send for CGFontPtr {}
unsafe impl Sync for CGFontPtr {}

pub(crate) static ETBOOK_ROMAN: OnceLock<CGFontPtr> = OnceLock::new();
pub(crate) static ETBOOK_BOLD: OnceLock<CGFontPtr> = OnceLock::new();
pub(crate) static ETBOOK_ITALIC: OnceLock<CGFontPtr> = OnceLock::new();

// Channel to send document from async thread to main thread
static DOCUMENT_SENDER: std::sync::OnceLock<mpsc::Sender<Document>> = std::sync::OnceLock::new();

// ---------------------------------------------------------------------------
// ViewToolkit implementation
// ---------------------------------------------------------------------------

struct NativeViewToolkit {
    document: Option<Document>,
}

impl NativeViewToolkit {
    fn new() -> Self {
        Self { document: None }
    }
}

impl ViewToolkit for NativeViewToolkit {
    fn set_document(&mut self, doc: Document) {
        self.document = Some(doc);
    }
}

// ---------------------------------------------------------------------------
// App Delegate
// ---------------------------------------------------------------------------

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AppDelegate"]
    pub struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            let mtm = MainThreadMarker::from(self);
            let window = create_window(mtm);

            // Get content rect and create container view
            let content_rect = window.contentView().unwrap().frame();
            let container = NSView::initWithFrame(mtm.alloc(), content_rect);

            // Create userland bar at bottom
            let (userland_bar, user_input, status_panel) = create_userland_bar(content_rect, mtm);

            // Set initial URL in user input
            let url = CURRENT_URL.with(|u| u.borrow().clone());
            user_input.setStringValue(&objc2_foundation::NSString::from_str(&url));

            USER_INPUT.with(|ui| *ui.borrow_mut() = Some(user_input));
            STATUS_PANEL.with(|sp| *sp.borrow_mut() = Some(status_panel));

            // Create scroll view (above userland bar)
            let scroll_rect = NSRect::new(
                NSPoint::new(0.0, USERLAND_BAR_HEIGHT),
                NSSize::new(content_rect.size.width, content_rect.size.height - USERLAND_BAR_HEIGHT),
            );
            let scroll_view = create_scroll_view(scroll_rect, mtm);
            let text_view = create_text_view(&scroll_view, mtm);

            // Store text view for later updates
            TEXT_VIEW.with(|tv| *tv.borrow_mut() = Some(text_view.clone()));

            // Set loading message
            let loading_text = objc2_foundation::NSString::from_str("Loading...");
            text_view.setString(&loading_text);

            // Create top fade gradient view
            let top_fade = create_top_fade_view(content_rect, mtm);
            TOP_FADE_VIEW.with(|tf| *tf.borrow_mut() = Some(top_fade.clone()));

            // Add subviews to container
            container.addSubview(&scroll_view);
            container.addSubview(&userland_bar);
            container.addSubview(&top_fade); // On top of scroll view

            // Enable autoresizing for scroll view
            scroll_view.setAutoresizingMask(
                objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
                    | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            // Userland bar: fixed height, width stretches
            userland_bar.setAutoresizingMask(
                objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable,
            );
            // Top fade: fixed height at top, width stretches
            top_fade.setAutoresizingMask(
                objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
                    | objc2_app_kit::NSAutoresizingMaskOptions::ViewMinYMargin,
            );

            // Set container as content view
            window.setContentView(Some(&container));

            // Show window
            window.center();
            window.makeKeyAndOrderFront(None);

            // Set window delegate for resize handling
            let win_delegate = WindowDelegate::new(mtm);
            let win_delegate_proto: &ProtocolObject<dyn NSWindowDelegate> =
                ProtocolObject::from_ref(&*win_delegate);
            window.setDelegate(Some(win_delegate_proto));

            // Store window and delegate to prevent deallocation
            WINDOW_DELEGATE.with(|wd| *wd.borrow_mut() = Some(win_delegate));
            WINDOW.with(|w| *w.borrow_mut() = Some(window));

            // Initial text container sizing
            update_text_container_width();
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn should_terminate_after_last_window_closed(&self, _sender: &NSApplication) -> bool {
            true
        }
    }
);

impl AppDelegate {
    fn new(_mtm: MainThreadMarker) -> Retained<Self> {
        let class = Self::class();
        unsafe {
            let obj: *mut Self = objc2::msg_send![class, new];
            Retained::from_raw(obj).unwrap()
        }
    }
}

// ---------------------------------------------------------------------------
// Window Delegate (handles resize for responsive text)
// ---------------------------------------------------------------------------

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WindowDelegate"]
    pub struct WindowDelegate;

    unsafe impl NSObjectProtocol for WindowDelegate {}

    unsafe impl NSWindowDelegate for WindowDelegate {
        #[unsafe(method(windowDidResize:))]
        fn window_did_resize(&self, _notification: &NSNotification) {
            update_text_container_width();
        }
    }
);

impl WindowDelegate {
    fn new(_mtm: MainThreadMarker) -> Retained<Self> {
        let class = Self::class();
        unsafe {
            let obj: *mut Self = objc2::msg_send![class, new];
            Retained::from_raw(obj).unwrap()
        }
    }
}

/// Apply AA mode settings to a text view via its layer.
fn configure_text_view_aa(text_view: &NSTextView) {
    let aa_mode = AA_MODE.with(|m| m.get());

    // Make the view layer-backed so we can configure rendering
    text_view.setWantsLayer(true);

    if let Some(layer) = text_view.layer() {
        // Set layer properties based on AA mode
        match aa_mode {
            AAMode::Default => {
                // Default rendering - no changes needed
            }
            AAMode::NoSmoothing => {
                // Disable font smoothing by setting magnification filter
                // This approximates sharper rendering
                unsafe {
                    // Set shouldRasterize to get sharper edges
                    let _: () = objc2::msg_send![&*layer, setShouldRasterize: true];
                    let _: () = objc2::msg_send![&*layer, setRasterizationScale: 2.0f64];
                }
            }
            AAMode::NoAA => {
                // Try to disable AA by using nearest-neighbor filtering
                unsafe {
                    let _: () = objc2::msg_send![&*layer, setShouldRasterize: true];
                    let _: () = objc2::msg_send![&*layer, setRasterizationScale: 1.0f64];
                    // Use nearest neighbor magnification filter
                    let _: () = objc2::msg_send![&*layer, setMagnificationFilter: ns_string!("nearest")];
                    let _: () = objc2::msg_send![&*layer, setMinificationFilter: ns_string!("nearest")];
                }
            }
        }
    }
}

/// Update text container width based on window size.
/// Uses min(available_width, MAX_CONTENT_WIDTH) for responsive reflow.
fn update_text_container_width() {
    WINDOW.with(|w| {
        if let Some(window) = w.borrow().as_ref() {
            let content_width = window.contentView().map(|v| v.frame().size.width).unwrap_or(800.0);
            // Available width = content width - 2 * inset
            let available = content_width - (TEXT_INSET * 2.0);
            let text_width = available.clamp(200.0, MAX_CONTENT_WIDTH);

            TEXT_VIEW.with(|tv| {
                if let Some(text_view) = tv.borrow().as_ref() {
                    if let Some(container) = unsafe { text_view.textContainer() } {
                        container.setContainerSize(NSSize::new(text_width, f64::MAX));
                    }
                }
            });
        }
    });
}

// ---------------------------------------------------------------------------
// Window Creation
// ---------------------------------------------------------------------------

/// Height of the fade gradient at top of text view
const TOP_FADE_HEIGHT: f64 = 40.0;

fn create_window(mtm: MainThreadMarker) -> Retained<NSWindow> {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(800.0, 900.0));

    // Use FullSizeContentView to extend content behind the title bar
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView;

    // SAFETY: All parameters are valid
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            frame,
            style,
            NSBackingStoreType::Buffered,
            false,
        )
    };

    // Make title bar transparent and hide title
    window.setTitlebarAppearsTransparent(true);
    unsafe {
        // NSWindowTitleHidden = 1
        let _: () = objc2::msg_send![&window, setTitleVisibility: 1i64];
    }

    // Set title based on AA mode
    let aa_mode = AA_MODE.with(|m| m.get());
    let title = match aa_mode {
        AAMode::Default => "Wallets Reader (Default AA)",
        AAMode::NoSmoothing => "Wallets Reader (No Font Smoothing)",
        AAMode::NoAA => "Wallets Reader (No Anti-Aliasing)",
    };
    let ns_title = objc2_foundation::NSString::from_str(title);
    window.setTitle(&ns_title);
    window.setMinSize(NSSize::new(400.0, 300.0));

    // Set background color from current colour mode
    let palette = COLOUR_MODE.with(|m| m.borrow().palette());
    let bg_color = palette.background_color();
    window.setBackgroundColor(Some(&bg_color));

    // SAFETY: We manage the window ourselves
    unsafe { window.setReleasedWhenClosed(false) };

    window
}

// ---------------------------------------------------------------------------
// Top Fade Gradient View
// ---------------------------------------------------------------------------

/// Create a gradient view that fades from background color to transparent at the top.
fn create_top_fade_view(content_rect: NSRect, mtm: MainThreadMarker) -> Retained<NSView> {
    let fade_frame = NSRect::new(
        NSPoint::new(0.0, content_rect.size.height - TOP_FADE_HEIGHT),
        NSSize::new(content_rect.size.width, TOP_FADE_HEIGHT),
    );
    let fade_view = NSView::initWithFrame(mtm.alloc(), fade_frame);

    // Enable layer backing for gradient
    fade_view.setWantsLayer(true);

    // Update the gradient with current colour mode
    update_top_fade_gradient(&fade_view);

    // Don't intercept mouse events - let them pass through
    unsafe {
        let _: () = objc2::msg_send![&fade_view, setAcceptsMouseMovedEvents: false];
    }

    fade_view
}

/// Update the top fade gradient for the current colour mode.
fn update_top_fade_gradient(fade_view: &NSView) {
    if let Some(layer) = fade_view.layer() {
        let palette = COLOUR_MODE.with(|m| m.borrow().palette());
        let bg = palette.background;

        #[link(name = "QuartzCore", kind = "framework")]
        extern "C" {}

        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" {
            fn CGColorCreateGenericRGB(red: f64, green: f64, blue: f64, alpha: f64) -> *mut std::ffi::c_void;
        }

        #[link(name = "objc", kind = "dylib")]
        extern "C" {
            fn objc_msgSend(receiver: *mut std::ffi::c_void, sel: *const std::ffi::c_void, ...);
            fn objc_getClass(name: *const std::ffi::c_char) -> *mut std::ffi::c_void;
        }

        unsafe {
            // Create a CAGradientLayer using objc_getClass
            let class_name = b"CAGradientLayer\0";
            let gradient_class = objc_getClass(class_name.as_ptr() as *const _);
            let sel_layer = objc2::sel!(layer);
            let sel_layer_ptr: *const std::ffi::c_void = std::mem::transmute(sel_layer);
            let gradient_layer: *mut std::ffi::c_void = {
                let func: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void) -> *mut std::ffi::c_void =
                    std::mem::transmute(objc_msgSend as *const ());
                func(gradient_class, sel_layer_ptr)
            };

            // Set frame to match fade view bounds
            let bounds = fade_view.bounds();
            let frame_struct = [bounds.origin.x, bounds.origin.y, bounds.size.width, bounds.size.height];
            let sel_set_frame = objc2::sel!(setFrame:);
            let sel_ptr: *const std::ffi::c_void = std::mem::transmute(sel_set_frame);
            let func: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, [f64; 4]) =
                std::mem::transmute(objc_msgSend as *const ());
            func(gradient_layer, sel_ptr, frame_struct);

            // Create colors: opaque at top, transparent at bottom
            let opaque_color = CGColorCreateGenericRGB(bg[0], bg[1], bg[2], 1.0);
            let transparent_color = CGColorCreateGenericRGB(bg[0], bg[1], bg[2], 0.0);

            // Create NSArray of colors using arrayWithObjects:count:
            let colors: [*mut std::ffi::c_void; 2] = [opaque_color, transparent_color];
            let array_class_name = b"NSArray\0";
            let array_class = objc_getClass(array_class_name.as_ptr() as *const _);
            let sel_array = objc2::sel!(arrayWithObjects:count:);
            let sel_array_ptr: *const std::ffi::c_void = std::mem::transmute(sel_array);
            let func: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, *const *mut std::ffi::c_void, usize) -> *mut std::ffi::c_void =
                std::mem::transmute(objc_msgSend as *const ());
            let colors_array = func(array_class, sel_array_ptr, colors.as_ptr(), 2);

            // Set colors
            let sel_set_colors = objc2::sel!(setColors:);
            let sel_ptr: *const std::ffi::c_void = std::mem::transmute(sel_set_colors);
            let func: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, *mut std::ffi::c_void) =
                std::mem::transmute(objc_msgSend as *const ());
            func(gradient_layer, sel_ptr, colors_array);

            // Set start and end points (CGPoint structs)
            // startPoint: (0.5, 0.0) - top center
            // endPoint: (0.5, 1.0) - bottom center
            let sel_set_start = objc2::sel!(setStartPoint:);
            let sel_start_ptr: *const std::ffi::c_void = std::mem::transmute(sel_set_start);
            let func: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, [f64; 2]) =
                std::mem::transmute(objc_msgSend as *const ());
            func(gradient_layer, sel_start_ptr, [0.5, 0.0]);

            let sel_set_end = objc2::sel!(setEndPoint:);
            let sel_end_ptr: *const std::ffi::c_void = std::mem::transmute(sel_set_end);
            func(gradient_layer, sel_end_ptr, [0.5, 1.0]);

            // Remove existing sublayers
            let layer_ptr = &*layer as *const _ as *mut std::ffi::c_void;
            let sel_sublayers = objc2::sel!(setSublayers:);
            let sel_sub_ptr: *const std::ffi::c_void = std::mem::transmute(sel_sublayers);
            let func: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, *mut std::ffi::c_void) =
                std::mem::transmute(objc_msgSend as *const ());

            // Create array with just the gradient layer
            let layers_array = {
                let layers: [*mut std::ffi::c_void; 1] = [gradient_layer];
                let func: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, *const *mut std::ffi::c_void, usize) -> *mut std::ffi::c_void =
                    std::mem::transmute(objc_msgSend as *const ());
                func(array_class, sel_array_ptr, layers.as_ptr(), 1)
            };
            func(layer_ptr, sel_sub_ptr, layers_array);
        }
    }
}

// ---------------------------------------------------------------------------
// Scroll View Creation
// ---------------------------------------------------------------------------

fn create_scroll_view(frame: NSRect, mtm: MainThreadMarker) -> Retained<NSScrollView> {
    let scroll_view = NSScrollView::initWithFrame(mtm.alloc(), frame);

    scroll_view.setHasVerticalScroller(true);
    scroll_view.setHasHorizontalScroller(false);
    scroll_view.setAutohidesScrollers(true);

    // Set background color from current colour mode
    let palette = COLOUR_MODE.with(|m| m.borrow().palette());
    let bg_color = palette.background_color();
    scroll_view.setBackgroundColor(&bg_color);

    scroll_view
}

// ---------------------------------------------------------------------------
// Text View Creation
// ---------------------------------------------------------------------------

fn create_text_view(scroll_view: &NSScrollView, mtm: MainThreadMarker) -> Retained<ReaderTextView> {
    let content_size = scroll_view.contentSize();

    let text_frame = NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(content_size.width, content_size.height),
    );

    let text_view = ReaderTextView::new_with_frame(text_frame, mtm);

    text_view.setEditable(false);
    text_view.setSelectable(true);
    text_view.setRichText(true);

    // Set background color from current colour mode
    let palette = COLOUR_MODE.with(|m| m.borrow().palette());
    let bg_color = palette.background_color();
    text_view.setBackgroundColor(&bg_color);

    // Margins (Tufte style: generous left/right, comfortable top)
    text_view.setTextContainerInset(NSSize::new(80.0, 60.0));

    // Text container: track view width but cap at MAX_CONTENT_WIDTH
    // Text will reflow when window is narrow, stay at max when wide
    if let Some(container) = unsafe { text_view.textContainer() } {
        // Don't track view width - we'll set it explicitly
        container.setWidthTracksTextView(false);
        container.setLineFragmentPadding(0.0);
        // Initial width is max content width; will reflow if window is narrower
        container.setContainerSize(NSSize::new(MAX_CONTENT_WIDTH, f64::MAX));
    }

    // Configure layout manager for predictable text rendering
    if let Some(layout_manager) = unsafe { text_view.layoutManager() } {
        // Don't use font leading (makes line spacing more predictable)
        layout_manager.setUsesFontLeading(false);
    }

    // Enable live resize for responsive reflow
    text_view.setAutoresizingMask(
        objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
            | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
    );

    text_view.setMinSize(NSSize::new(0.0, content_size.height));
    text_view.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
    text_view.setVerticallyResizable(true);
    text_view.setHorizontallyResizable(false);

    scroll_view.setDocumentView(Some(&text_view));

    // Apply AA mode settings
    configure_text_view_aa(&text_view);

    // Configure link appearance (override default blue)
    configure_link_appearance(&text_view);

    text_view
}

/// Configure link text attributes to use our custom colors instead of system blue
fn configure_link_appearance(text_view: &ReaderTextView) {
    let palette = COLOUR_MODE.with(|m| m.borrow().palette());
    configure_link_appearance_with_palette(text_view, &palette);
}

// ---------------------------------------------------------------------------
// Userland Bar Creation
// ---------------------------------------------------------------------------

/// Create the userland bar containing URL input and status panel.
/// Returns (container_view, user_input_field, status_panel_field).
fn create_userland_bar(
    content_rect: NSRect,
    mtm: MainThreadMarker,
) -> (Retained<NSView>, Retained<NSTextField>, Retained<NSTextField>) {
    let palette = COLOUR_MODE.with(|m| m.borrow().palette());

    // Container view for the bar
    let bar_frame = NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(content_rect.size.width, USERLAND_BAR_HEIGHT),
    );
    let bar = NSView::initWithFrame(mtm.alloc(), bar_frame);

    // Bar background colour (slightly darker than document background)
    let bg = palette.background;
    let darken = 0.02;
    let r = (bg[0] - darken).max(0.0);
    let g = (bg[1] - darken).max(0.0);
    let b = (bg[2] - darken).max(0.0);

    bar.setWantsLayer(true);
    if let Some(layer) = bar.layer() {
        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" {
            fn CGColorCreateGenericRGB(red: f64, green: f64, blue: f64, alpha: f64) -> *mut std::ffi::c_void;
        }

        unsafe {
            let cg_color = CGColorCreateGenericRGB(r, g, b, 1.0);
            // Use raw objc_msgSend to avoid RefEncode requirement
            #[link(name = "objc", kind = "dylib")]
            extern "C" {
                fn objc_msgSend(receiver: *mut std::ffi::c_void, sel: *const std::ffi::c_void, ...);
            }
            let sel = objc2::sel!(setBackgroundColor:);
            let layer_ptr = &*layer as *const _ as *mut std::ffi::c_void;
            let sel_ptr: *const std::ffi::c_void = std::mem::transmute(sel);
            objc_msgSend(layer_ptr, sel_ptr, cg_color);
        }
    }

    // User input field (URL display, left side)
    // Reserve space for: padding + input + padding + status + padding + hamburger + padding
    let input_width = content_rect.size.width - STATUS_PANEL_WIDTH - HAMBURGER_BUTTON_WIDTH - USERLAND_BAR_PADDING * 4.0;
    let input_frame = NSRect::new(
        NSPoint::new(USERLAND_BAR_PADDING, 4.0),
        NSSize::new(input_width, USERLAND_BAR_HEIGHT - 8.0),
    );
    let user_input = NSTextField::initWithFrame(mtm.alloc(), input_frame);

    // Style the input field
    user_input.setBezeled(false);
    user_input.setDrawsBackground(false);
    user_input.setEditable(false);
    user_input.setSelectable(true);
    let body_color = palette.body;
    let text_color = objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(
        body_color[0], body_color[1], body_color[2], 0.7,
    );
    user_input.setTextColor(Some(&text_color));
    let font = unsafe { objc2_app_kit::NSFont::monospacedSystemFontOfSize_weight(11.0, objc2_app_kit::NSFontWeightRegular) };
    user_input.setFont(Some(&font));
    user_input.setStringValue(&objc2_foundation::NSString::from_str(""));

    // Autoresizing: stretch width with window
    user_input.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable);

    // Status panel (between input and hamburger)
    let panel_frame = NSRect::new(
        NSPoint::new(content_rect.size.width - STATUS_PANEL_WIDTH - HAMBURGER_BUTTON_WIDTH - USERLAND_BAR_PADDING * 2.0, 4.0),
        NSSize::new(STATUS_PANEL_WIDTH, USERLAND_BAR_HEIGHT - 8.0),
    );
    let status_panel = NSTextField::initWithFrame(mtm.alloc(), panel_frame);

    // Style the status panel
    status_panel.setBezeled(false);
    status_panel.setDrawsBackground(false);
    status_panel.setEditable(false);
    status_panel.setSelectable(false);
    status_panel.setTextColor(Some(&text_color));
    status_panel.setFont(Some(&font));
    status_panel.setAlignment(objc2_app_kit::NSTextAlignment::Right);

    // Initial status
    update_status_panel_text(&status_panel);

    // Autoresizing: keep on right side
    status_panel.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewMinXMargin);

    // Hamburger button (far right)
    let hamburger_frame = NSRect::new(
        NSPoint::new(content_rect.size.width - HAMBURGER_BUTTON_WIDTH - USERLAND_BAR_PADDING, 2.0),
        NSSize::new(HAMBURGER_BUTTON_WIDTH, USERLAND_BAR_HEIGHT - 4.0),
    );
    let hamburger = objc2_app_kit::NSButton::initWithFrame(mtm.alloc(), hamburger_frame);
    hamburger.setTitle(&objc2_foundation::NSString::from_str("☰"));
    #[allow(deprecated)]
    hamburger.setBezelStyle(objc2_app_kit::NSBezelStyle::Inline);
    hamburger.setBordered(false);

    // Style hamburger button text
    let hamburger_font = objc2_app_kit::NSFont::systemFontOfSize(16.0);
    unsafe {
        let _: () = objc2::msg_send![&hamburger, setFont: &*hamburger_font];
    }

    // Set action for hamburger button
    unsafe {
        hamburger.setTarget(Some(&hamburger));
        hamburger.setAction(Some(objc2::sel!(toggleDrawer)));
    }

    // Autoresizing: keep on right side
    hamburger.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewMinXMargin);

    // Store hamburger button reference
    HAMBURGER_BUTTON.with(|hb| *hb.borrow_mut() = Some(hamburger.clone()));

    // Add fields to bar
    bar.addSubview(&user_input);
    bar.addSubview(&status_panel);
    bar.addSubview(&hamburger);

    (bar, user_input, status_panel)
}

/// Update the status panel text with current font scale and colour mode.
fn update_status_panel_text(panel: &NSTextField) {
    let scale = document_renderer::font_scale();
    let mode = COLOUR_MODE.with(|m| *m.borrow());

    let status_text = format!("{:.0}%  {}", scale * 100.0, mode.name());
    panel.setStringValue(&objc2_foundation::NSString::from_str(&status_text));
}

/// Update the status panel (call after font scale or colour mode changes).
pub(crate) fn refresh_status_panel() {
    STATUS_PANEL.with(|sp| {
        if let Some(panel) = sp.borrow().as_ref() {
            update_status_panel_text(panel);
        }
    });
}

/// Set the URL displayed in the user input field.
fn set_url(url: &str) {
    CURRENT_URL.with(|u| *u.borrow_mut() = url.to_string());
    USER_INPUT.with(|ui| {
        if let Some(input) = ui.borrow().as_ref() {
            input.setStringValue(&objc2_foundation::NSString::from_str(url));
        }
    });
}

// ---------------------------------------------------------------------------
// Drawer
// ---------------------------------------------------------------------------

/// Check if the drawer is open.
pub(crate) fn is_drawer_open() -> bool {
    DRAWER_OPEN.with(|d| d.get())
}

/// Toggle the drawer open/closed.
pub(crate) fn toggle_drawer() {
    let is_open = DRAWER_OPEN.with(|d| d.get());

    if is_open {
        close_drawer();
    } else {
        open_drawer();
    }
}

/// Open the drawer.
fn open_drawer() {
    DRAWER_OPEN.with(|d| d.set(true));

    // Create drawer view if needed
    DRAWER_VIEW.with(|dv| {
        if dv.borrow().is_none() {
            if let Some(mtm) = MainThreadMarker::new() {
                let drawer = create_drawer_view(mtm);
                *dv.borrow_mut() = Some(drawer);
            }
        }
    });

    // Add drawer view to window and animate
    WINDOW.with(|w| {
        if let Some(window) = w.borrow().as_ref() {
            if let Some(content_view) = window.contentView() {
                DRAWER_VIEW.with(|dv| {
                    if let Some(drawer) = dv.borrow().as_ref() {
                        // Position drawer on the right side
                        let content_frame = content_view.frame();
                        let drawer_frame = NSRect::new(
                            NSPoint::new(content_frame.size.width - DRAWER_WIDTH, USERLAND_BAR_HEIGHT),
                            NSSize::new(DRAWER_WIDTH, content_frame.size.height - USERLAND_BAR_HEIGHT),
                        );
                        drawer.setFrame(drawer_frame);
                        drawer.setHidden(false);

                        // Add to content view if not already
                        if unsafe { drawer.superview() }.is_none() {
                            content_view.addSubview(drawer);
                        }
                    }
                });
            }
        }
    });

    // Shrink scroll view to make room
    resize_scroll_view_for_drawer(true);
}

/// Close the drawer.
fn close_drawer() {
    DRAWER_OPEN.with(|d| d.set(false));

    // Hide drawer view
    DRAWER_VIEW.with(|dv| {
        if let Some(drawer) = dv.borrow().as_ref() {
            drawer.setHidden(true);
        }
    });

    // Restore scroll view size
    resize_scroll_view_for_drawer(false);
}

/// Drawer animation duration
const DRAWER_ANIMATION_DURATION: f64 = 0.25;
/// Corner radius for the content card when drawer is open
const DRAWER_CARD_CORNER_RADIUS: f64 = 12.0;
/// Inset for the card effect when drawer is open
const DRAWER_CARD_INSET: f64 = 8.0;

/// Resize the scroll view when drawer opens/closes with animation.
fn resize_scroll_view_for_drawer(drawer_open: bool) {
    WINDOW.with(|w| {
        if let Some(window) = w.borrow().as_ref() {
            if let Some(content_view) = window.contentView() {
                let content_frame = content_view.frame();

                // Find and resize the scroll view (first subview above userland bar)
                let subviews = content_view.subviews();
                for i in 0..subviews.len() {
                    let subview = subviews.objectAtIndex(i);
                    // Check if this is the scroll view (by checking position)
                    if subview.frame().origin.y > 0.0 && subview.frame().origin.y < 100.0 {
                        // This is the scroll view (above the userland bar)
                        let (new_frame, corner_radius) = if drawer_open {
                            // Card effect: inset from edges with rounded corners
                            let inset = DRAWER_CARD_INSET;
                            (
                                NSRect::new(
                                    NSPoint::new(inset, USERLAND_BAR_HEIGHT + inset),
                                    NSSize::new(
                                        content_frame.size.width - DRAWER_WIDTH - inset * 2.0,
                                        content_frame.size.height - USERLAND_BAR_HEIGHT - inset * 2.0,
                                    ),
                                ),
                                DRAWER_CARD_CORNER_RADIUS,
                            )
                        } else {
                            (
                                NSRect::new(
                                    NSPoint::new(0.0, USERLAND_BAR_HEIGHT),
                                    NSSize::new(
                                        content_frame.size.width,
                                        content_frame.size.height - USERLAND_BAR_HEIGHT,
                                    ),
                                ),
                                0.0,
                            )
                        };

                        // Animate the frame change
                        animate_view_frame(&subview, new_frame);

                        // Set corner radius on the scroll view's layer
                        subview.setWantsLayer(true);
                        if let Some(layer) = subview.layer() {
                            // Animate corner radius using raw message send
                            animate_layer_corner_radius(&layer as *const _ as *mut std::ffi::c_void, corner_radius);
                            // Clip to bounds for rounded corners
                            layer.setMasksToBounds(drawer_open);
                        }
                        break;
                    }
                }
            }
        }
    });
}

/// Animate a view's frame using NSAnimationContext.
fn animate_view_frame(view: &NSView, new_frame: NSRect) {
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
        func_duration(context, sel_duration_ptr, DRAWER_ANIMATION_DURATION);

        // Set timing function (ease-out)
        let timing_class = objc2::class!(CAMediaTimingFunction);
        let timing_class_ptr = timing_class as *const _ as *mut std::ffi::c_void;
        let ease_out_name = objc2_foundation::NSString::from_str("easeInEaseOut");
        let sel_func_name = objc2::sel!(functionWithName:);
        let sel_func_ptr: *const std::ffi::c_void = std::mem::transmute(sel_func_name);
        let func_timing: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, *mut std::ffi::c_void) -> *mut std::ffi::c_void =
            std::mem::transmute(objc_msgSend as *const ());
        let timing_function = func_timing(timing_class_ptr, sel_func_ptr, &*ease_out_name as *const _ as *mut _);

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
fn animate_layer_corner_radius(layer_ptr: *mut std::ffi::c_void, radius: f64) {
    #[link(name = "objc", kind = "dylib")]
    extern "C" {
        fn objc_msgSend(receiver: *mut std::ffi::c_void, sel: *const std::ffi::c_void, ...);
    }

    unsafe {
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
        func_duration(animation, sel_duration_ptr, DRAWER_ANIMATION_DURATION);

        // Add animation to layer
        let sel_add = objc2::sel!(addAnimation:forKey:);
        let sel_add_ptr: *const std::ffi::c_void = std::mem::transmute(sel_add);
        let anim_key = objc2_foundation::NSString::from_str("cornerRadius");
        let func_add: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, *mut std::ffi::c_void, *mut std::ffi::c_void) =
            std::mem::transmute(objc_msgSend as *const ());
        func_add(layer_ptr, sel_add_ptr, animation, &*anim_key as *const _ as *mut _);

        // Also set the model value using message send
        let sel_set_radius = objc2::sel!(setCornerRadius:);
        let sel_set_radius_ptr: *const std::ffi::c_void = std::mem::transmute(sel_set_radius);
        let func_set_radius: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, f64) =
            std::mem::transmute(objc_msgSend as *const ());
        func_set_radius(layer_ptr, sel_set_radius_ptr, radius);
    }
}

/// Create the drawer view with tabs.
fn create_drawer_view(mtm: MainThreadMarker) -> Retained<NSView> {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(DRAWER_WIDTH, 400.0));
    let drawer = NSView::initWithFrame(mtm.alloc(), frame);

    // Dark background
    drawer.setWantsLayer(true);
    if let Some(layer) = drawer.layer() {
        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" {
            fn CGColorCreateGenericRGB(red: f64, green: f64, blue: f64, alpha: f64) -> *mut std::ffi::c_void;
        }

        unsafe {
            let cg_color = CGColorCreateGenericRGB(0.12, 0.12, 0.12, 1.0);
            #[link(name = "objc", kind = "dylib")]
            extern "C" {
                fn objc_msgSend(receiver: *mut std::ffi::c_void, sel: *const std::ffi::c_void, ...);
            }
            let sel = objc2::sel!(setBackgroundColor:);
            let layer_ptr = &*layer as *const _ as *mut std::ffi::c_void;
            let sel_ptr: *const std::ffi::c_void = std::mem::transmute(sel);
            objc_msgSend(layer_ptr, sel_ptr, cg_color);
        }
    }

    // Add tab labels
    let tabs = [
        ("Bookmarks", [0.30, 0.85, 0.40]),  // green
        ("History", [0.95, 0.55, 0.30]),    // orange
        ("Settings", [0.55, 0.75, 0.90]),   // blue
    ];

    for (i, (name, color)) in tabs.iter().enumerate() {
        let y = frame.size.height - 60.0 - (i as f64 * 50.0);

        // Tab label
        let label_frame = NSRect::new(
            NSPoint::new(20.0, y),
            NSSize::new(DRAWER_WIDTH - 40.0, 40.0),
        );
        let label = NSTextField::initWithFrame(mtm.alloc(), label_frame);
        label.setBezeled(false);
        label.setDrawsBackground(false);
        label.setEditable(false);
        label.setSelectable(false);

        let text_color = objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(
            color[0], color[1], color[2], 1.0,
        );
        label.setTextColor(Some(&text_color));
        let font = objc2_app_kit::NSFont::systemFontOfSize(16.0);
        label.setFont(Some(&font));
        label.setStringValue(&objc2_foundation::NSString::from_str(name));

        drawer.addSubview(&label);
    }

    drawer
}

// ---------------------------------------------------------------------------
// History Navigation
// ---------------------------------------------------------------------------

/// Navigate to a URL, adding it to history.
/// If we're not at the end of history, truncate forward history.
pub(crate) fn navigate_to(url: &str) {
    HISTORY.with(|h| {
        let mut history = h.borrow_mut();
        let current_index = HISTORY_INDEX.with(|i| i.get());

        // If we're not at the end, truncate forward history
        if current_index + 1 < history.len() {
            history.truncate(current_index + 1);
        }

        // Add new URL to history
        history.push(url.to_string());
        HISTORY_INDEX.with(|i| i.set(history.len() - 1));
    });

    // Update UI and load the URL
    set_url(url);
    load_url(url);
}

/// Go back in history. Returns true if successful.
pub(crate) fn navigate_back() -> bool {
    let can_go = HISTORY_INDEX.with(|i| i.get() > 0);
    if !can_go {
        return false;
    }

    HISTORY_INDEX.with(|i| i.set(i.get() - 1));

    let url = HISTORY.with(|h| {
        let history = h.borrow();
        let index = HISTORY_INDEX.with(|i| i.get());
        history.get(index).cloned()
    });

    if let Some(url) = url {
        set_url(&url);
        load_url(&url);
        true
    } else {
        false
    }
}

/// Go forward in history. Returns true if successful.
pub(crate) fn navigate_forward() -> bool {
    let can_go = HISTORY.with(|h| {
        let history = h.borrow();
        let index = HISTORY_INDEX.with(|i| i.get());
        index + 1 < history.len()
    });

    if !can_go {
        return false;
    }

    HISTORY_INDEX.with(|i| i.set(i.get() + 1));

    let url = HISTORY.with(|h| {
        let history = h.borrow();
        let index = HISTORY_INDEX.with(|i| i.get());
        history.get(index).cloned()
    });

    if let Some(url) = url {
        set_url(&url);
        load_url(&url);
        true
    } else {
        false
    }
}

/// Load a URL by resolving the protocol and displaying the document.
fn load_url(url: &str) {
    let url = url.to_string();

    // Spawn async task to fetch document
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            match protocols::resolve(&url).await {
                Ok(protocol) => {
                    let mut toolkit = NativeViewToolkit::new();
                    protocol.build(&mut toolkit);
                    if let Some(doc) = toolkit.document {
                        // Dispatch to main thread
                        unsafe {
                            use std::ffi::c_void;
                            extern "C" {
                                fn dispatch_async_f(
                                    queue: *mut c_void,
                                    context: *mut c_void,
                                    work: extern "C" fn(*mut c_void),
                                );
                                static _dispatch_main_q: c_void;
                            }

                            let doc_box = Box::new(doc);
                            let doc_ptr = Box::into_raw(doc_box) as *mut c_void;

                            extern "C" fn display_callback(context: *mut c_void) {
                                unsafe {
                                    let doc = Box::from_raw(context as *mut Document);
                                    display_document(&doc);
                                }
                            }

                            dispatch_async_f(
                                std::ptr::addr_of!(_dispatch_main_q) as *mut c_void,
                                doc_ptr,
                                display_callback,
                            );
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Protocol error: {e}");
                }
            }
        });
    });
}

// ---------------------------------------------------------------------------
// Heading Navigation (for keyboard.rs)
// ---------------------------------------------------------------------------

/// Jump to the next heading. Returns true if successful.
pub(crate) fn jump_to_next_heading() -> bool {
    HEADINGS.with(|h| {
        let headings = h.borrow();
        if headings.is_empty() {
            return false;
        }

        FOCUSED_HEADING.with(|f| {
            let mut focused = f.borrow_mut();
            let next = match *focused {
                Some(i) if i + 1 < headings.len() => i + 1,
                Some(_) => 0, // Wrap around
                None => 0,
            };
            *focused = Some(next);

            // Scroll to the heading
            TEXT_VIEW.with(|tv| {
                if let Some(text_view) = tv.borrow().as_ref() {
                    let location = headings[next].location;
                    let range = objc2_foundation::NSRange::new(location, 0);
                    text_view.scrollRangeToVisible(range);
                }
            });

            true
        })
    })
}

/// Jump to the previous heading. Returns true if successful.
pub(crate) fn jump_to_previous_heading() -> bool {
    HEADINGS.with(|h| {
        let headings = h.borrow();
        if headings.is_empty() {
            return false;
        }

        FOCUSED_HEADING.with(|f| {
            let mut focused = f.borrow_mut();
            let prev = match *focused {
                Some(i) if i > 0 => i - 1,
                Some(_) => headings.len() - 1, // Wrap around
                None => headings.len() - 1,
            };
            *focused = Some(prev);

            // Scroll to the heading
            TEXT_VIEW.with(|tv| {
                if let Some(text_view) = tv.borrow().as_ref() {
                    let location = headings[prev].location;
                    let range = objc2_foundation::NSRange::new(location, 0);
                    text_view.scrollRangeToVisible(range);
                }
            });

            true
        })
    })
}

// ---------------------------------------------------------------------------
// Font Scaling
// ---------------------------------------------------------------------------

/// Increase font scale by one step and re-render the document.
pub(crate) fn increase_font_scale() {
    let current = document_renderer::font_scale();
    let new_scale = current + document_renderer::FONT_SCALE_STEP;
    document_renderer::set_font_scale(new_scale);

    // Update status panel
    refresh_status_panel();

    // Re-render the document with new scale
    let doc = CURRENT_DOCUMENT.with(|d| d.borrow().clone());
    if let Some(doc) = doc {
        display_document(&doc);
    }
}

/// Decrease font scale by one step and re-render the document.
pub(crate) fn decrease_font_scale() {
    let current = document_renderer::font_scale();
    let new_scale = current - document_renderer::FONT_SCALE_STEP;
    document_renderer::set_font_scale(new_scale);

    // Update status panel
    refresh_status_panel();

    // Re-render the document with new scale
    let doc = CURRENT_DOCUMENT.with(|d| d.borrow().clone());
    if let Some(doc) = doc {
        display_document(&doc);
    }
}

/// Reset font scale to 100% and re-render the document.
pub(crate) fn reset_font_scale() {
    document_renderer::set_font_scale(1.0);

    // Update status panel
    refresh_status_panel();

    // Re-render the document with new scale
    let doc = CURRENT_DOCUMENT.with(|d| d.borrow().clone());
    if let Some(doc) = doc {
        display_document(&doc);
    }
}

// ---------------------------------------------------------------------------
// Colour Mode
// ---------------------------------------------------------------------------

/// Cycle to the next colour mode and re-render the document.
pub(crate) fn cycle_colour_mode() {
    // Get the new mode
    let new_mode = COLOUR_MODE.with(|m| {
        let mut mode = m.borrow_mut();
        *mode = mode.next();
        *mode
    });

    // Apply the new mode to window/views
    apply_colour_mode(new_mode);

    // Update status panel
    refresh_status_panel();

    // Re-render the document with new colours
    // Clone the document first to release the borrow before calling display_document
    let doc = CURRENT_DOCUMENT.with(|d| d.borrow().clone());
    if let Some(doc) = doc {
        display_document(&doc);
    }
}

/// Apply the colour mode to window, scroll view, and text view backgrounds.
fn apply_colour_mode(mode: ColourMode) {
    let palette = mode.palette();
    let bg_color = palette.background_color();

    // Update window background
    WINDOW.with(|w| {
        if let Some(window) = w.borrow().as_ref() {
            window.setBackgroundColor(Some(&bg_color));

            // Update scroll view background
            if let Some(content_view) = window.contentView() {
                // The content view should be the scroll view
                if let Some(scroll_view) = content_view.downcast_ref::<NSScrollView>() {
                    scroll_view.setBackgroundColor(&bg_color);
                }
            }
        }
    });

    // Update text view background
    TEXT_VIEW.with(|tv| {
        if let Some(text_view) = tv.borrow().as_ref() {
            text_view.setBackgroundColor(&bg_color);

            // Update link appearance for new palette
            configure_link_appearance_with_palette(text_view, &palette);
        }
    });

    // Update top fade gradient
    TOP_FADE_VIEW.with(|tf| {
        if let Some(fade_view) = tf.borrow().as_ref() {
            update_top_fade_gradient(fade_view);
        }
    });
}

/// Configure link text attributes with the given palette
fn configure_link_appearance_with_palette(text_view: &ReaderTextView, palette: &ColourPalette) {
    let link_color = palette.link_color();
    let underline_style = objc2_foundation::NSNumber::new_i64(1); // NSUnderlineStyleSingle

    unsafe {
        let dict: *mut objc2::runtime::AnyObject = objc2::msg_send![
            objc2::class!(NSMutableDictionary),
            new
        ];

        let _: () = objc2::msg_send![
            dict,
            setObject: &*link_color,
            forKey: objc2_app_kit::NSForegroundColorAttributeName
        ];

        let _: () = objc2::msg_send![
            dict,
            setObject: &*underline_style,
            forKey: objc2_app_kit::NSUnderlineStyleAttributeName
        ];

        let _: () = objc2::msg_send![
            text_view,
            setLinkTextAttributes: dict
        ];
    }
}

// ---------------------------------------------------------------------------
// Document Display
// ---------------------------------------------------------------------------

fn display_document(doc: &Document) {
    let mtm = MainThreadMarker::new().expect("must be on main thread");

    // Store document for re-rendering on colour mode change
    CURRENT_DOCUMENT.with(|d| *d.borrow_mut() = Some(doc.clone()));

    // Set the palette before rendering
    let palette = COLOUR_MODE.with(|m| m.borrow().palette());
    document_renderer::set_palette(palette);

    TEXT_VIEW.with(|tv| {
        if let Some(text_view) = tv.borrow().as_ref() {
            let result = document_renderer::render_document(doc, mtm);

            // Store headings for keyboard navigation
            HEADINGS.with(|h| *h.borrow_mut() = result.headings);
            FOCUSED_HEADING.with(|f| *f.borrow_mut() = None);

            if let Some(text_storage) = unsafe { text_view.textStorage() } {
                text_storage.setAttributedString(&result.attributed_string);
            }

            // Update window title
            WINDOW.with(|w| {
                if let Some(window) = w.borrow().as_ref() {
                    if !doc.title.is_empty() {
                        let title = objc2_foundation::NSString::from_str(&doc.title);
                        window.setTitle(&title);
                    }
                }
            });
        }
    });
}

// ---------------------------------------------------------------------------
// Font Registration
// ---------------------------------------------------------------------------

fn register_fonts() {
    use core_graphics::data_provider::CGDataProvider;
    use core_graphics::font::CGFont;
    use foreign_types_shared::ForeignType;
    use std::ffi::c_void;
    use std::sync::Arc;

    #[link(name = "CoreText", kind = "framework")]
    extern "C" {
        fn CTFontManagerRegisterGraphicsFont(
            font: *mut c_void,
            error: *mut *mut c_void,
        ) -> bool;
    }

    let font_names = ["ET Book Roman", "ET Book Bold", "ET Book Italic"];
    let font_storages = [&ETBOOK_ROMAN, &ETBOOK_BOLD, &ETBOOK_ITALIC];

    for (i, font_data) in [ET_BOOK_ROMAN, ET_BOOK_BOLD, ET_BOOK_ITALIC].iter().enumerate() {
        let data_arc = Arc::new(font_data.to_vec());
        let provider = CGDataProvider::from_buffer(data_arc);
        match CGFont::from_data_provider(provider) {
            Ok(cg_font) => {
                let font_ptr = cg_font.as_ptr() as *mut c_void;

                // Register with font manager
                let result = unsafe {
                    CTFontManagerRegisterGraphicsFont(font_ptr, std::ptr::null_mut())
                };

                // Store the CGFont pointer for direct CTFont creation
                // We need to retain it since CGFont will be dropped
                unsafe {
                    extern "C" {
                        fn CGFontRetain(font: *mut c_void) -> *mut c_void;
                    }
                    let retained = CGFontRetain(font_ptr);
                    font_storages[i].set(CGFontPtr(retained)).ok();
                }

                eprintln!("Font registration {}: {} = {}", font_names[i], result, if result { "OK" } else { "FAILED" });
            }
            Err(_) => {
                eprintln!("Failed to create CGFont from {}", font_names[i]);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

fn main() {
    // Parse AA mode from environment variable
    let aa_mode = match std::env::var("AA_MODE").as_deref() {
        Ok("none") | Ok("noaa") => AAMode::NoAA,
        Ok("nosmooth") | Ok("sharp") => AAMode::NoSmoothing,
        _ => AAMode::Default,
    };
    AA_MODE.with(|m| m.set(aa_mode));
    eprintln!("Anti-aliasing mode: {:?}", aa_mode);

    // Register embedded fonts
    register_fonts();

    let uri = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "hello://".to_string());

    // Store initial URL for display and add to history
    CURRENT_URL.with(|u| *u.borrow_mut() = uri.clone());
    HISTORY.with(|h| h.borrow_mut().push(uri.clone()));
    HISTORY_INDEX.with(|i| i.set(0));

    eprintln!("Resolving {uri}...");

    // Create channel for document delivery
    let (tx, rx) = mpsc::channel::<Document>();
    DOCUMENT_SENDER.set(tx).ok();

    // Spawn async task to fetch document
    let uri_clone = uri.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            match protocols::resolve(&uri_clone).await {
                Ok(protocol) => {
                    let mut toolkit = NativeViewToolkit::new();
                    protocol.build(&mut toolkit);
                    if let Some(doc) = toolkit.document {
                        if let Some(tx) = DOCUMENT_SENDER.get() {
                            tx.send(doc).ok();
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Protocol error: {e}");
                }
            }
        });
    });

    // Set up main thread marker
    let mtm = MainThreadMarker::new().expect("must run on main thread");

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

    let delegate = AppDelegate::new(mtm);
    let delegate_proto: &ProtocolObject<dyn NSApplicationDelegate> =
        ProtocolObject::from_ref(&*delegate);
    app.setDelegate(Some(delegate_proto));

    // Poll for document on a timer (simple approach for PoC)
    std::thread::spawn(move || {
        loop {
            if let Ok(doc) = rx.recv_timeout(std::time::Duration::from_millis(100)) {
                // Need to dispatch to main thread
                // For now, store in a global and let main loop pick it up
                eprintln!("Document received: {}", doc.title);

                // Use dispatch_async to run on main thread
                // This is a simplified approach - in production we'd use proper Cocoa dispatch
                unsafe {
                    use std::ffi::c_void;

                    // dispatch functions are in libSystem, which is always linked
                    // Note: dispatch_get_main_queue is a macro that returns _dispatch_main_q
                    extern "C" {
                        fn dispatch_async_f(
                            queue: *mut c_void,
                            context: *mut c_void,
                            work: extern "C" fn(*mut c_void),
                        );
                        static _dispatch_main_q: c_void;
                    }

                    // Store document in a box and leak it for the callback
                    let doc_box = Box::new(doc);
                    let doc_ptr = Box::into_raw(doc_box) as *mut c_void;

                    extern "C" fn display_callback(context: *mut c_void) {
                        unsafe {
                            let doc = Box::from_raw(context as *mut Document);
                            display_document(&doc);
                        }
                    }

                    dispatch_async_f(
                        std::ptr::addr_of!(_dispatch_main_q) as *mut c_void,
                        doc_ptr,
                        display_callback,
                    );
                }
                break;
            }
        }
    });

    app.run();
}
