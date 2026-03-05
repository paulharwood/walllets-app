//! Native macOS reader using AppKit.
//!
//! Uses NSWindow + NSTextView for document rendering with full native text
//! layout, accessibility, and scroll physics.

mod colour;
mod document_renderer;
mod keyboard;
mod protocols;
mod userland;

pub(crate) use colour::{ColourMode, ColourPalette};

use std::cell::RefCell;
use std::sync::mpsc;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, ClassType, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSBackingStoreType,
    NSScrollView, NSTextView, NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask,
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
const PHOSPHOR_LIGHT: &[u8] = include_bytes!("../fonts/phosphor-light.ttf");

/// Max content width (Tufte style narrow column)
const MAX_CONTENT_WIDTH: f64 = 580.0;

// Margin on each side of the text
const TEXT_INSET: f64 = 80.0;

// Userland constants are in userland.rs
use userland::CONTROL_BAR_HEIGHT;

// Store window globally to prevent deallocation
thread_local! {
    static WINDOW: RefCell<Option<Retained<NSWindow>>> = const { RefCell::new(None) };
    static TEXT_VIEW: RefCell<Option<Retained<ReaderTextView>>> = const { RefCell::new(None) };
    static SCROLL_VIEW: RefCell<Option<Retained<NSScrollView>>> = const { RefCell::new(None) };
    static WINDOW_DELEGATE: RefCell<Option<Retained<WindowDelegate>>> = const { RefCell::new(None) };
    /// Heading positions for keyboard navigation.
    static HEADINGS: RefCell<Vec<document_renderer::HeadingPosition>> = const { RefCell::new(Vec::new()) };
    /// Current focused heading index (for H/L navigation).
    static FOCUSED_HEADING: RefCell<Option<usize>> = const { RefCell::new(None) };
    /// Current colour mode.
    static COLOUR_MODE: RefCell<ColourMode> = const { RefCell::new(ColourMode::Light) };
    /// Current document (for re-rendering on mode change).
    static CURRENT_DOCUMENT: RefCell<Option<wallets_core::Document>> = const { RefCell::new(None) };
    /// Current URL being displayed.
    static CURRENT_URL: RefCell<String> = const { RefCell::new(String::new()) };
    /// Navigation history (list of visited URLs).
    static HISTORY: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Current position in history (index into HISTORY).
    static HISTORY_INDEX: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Top fade gradient view.
    static TOP_FADE_VIEW: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };
    /// Whether the document view has been created.
    static VIEW_CREATED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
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
pub(crate) static PHOSPHOR_LIGHT_FONT: OnceLock<CGFontPtr> = OnceLock::new();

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

            // Set container background color - dark for empty state (userland surface)
            container.setWantsLayer(true);
            if let Some(layer) = container.layer() {
                #[link(name = "CoreGraphics", kind = "framework")]
                extern "C" {
                    fn CGColorCreateGenericRGB(red: f64, green: f64, blue: f64, alpha: f64) -> *mut std::ffi::c_void;
                }
                unsafe {
                    // Dark background for userland surface
                    let cg_color = CGColorCreateGenericRGB(0.12, 0.12, 0.12, 1.0);
                    let layer_ptr = &*layer as *const _ as *mut std::ffi::c_void;
                    let sel = objc2::sel!(setBackgroundColor:);
                    let sel_ptr: *const std::ffi::c_void = std::mem::transmute(sel);
                    #[link(name = "objc", kind = "dylib")]
                    extern "C" {
                        fn objc_msgSend(receiver: *mut std::ffi::c_void, sel: *const std::ffi::c_void, ...);
                    }
                    objc_msgSend(layer_ptr, sel_ptr, cg_color);
                }
            }

            // Create action handler for button clicks and text field actions
            let action_handler = ActionHandler::new(mtm);

            // Create control bar at bottom - this is the persistent control surface
            let (control_bar, url_input, _status_panel) = userland::create_control_bar(content_rect, mtm);

            // Set URL input action to navigate
            unsafe {
                url_input.setTarget(Some(&action_handler));
                url_input.setAction(Some(objc2::sel!(navigateToUrl:)));
            }

            // Set hamburger button action to toggle reveal
            userland::MENU_BUTTON.with(|mb| {
                if let Some(menu_button) = mb.borrow().as_ref() {
                    unsafe {
                        menu_button.setTarget(Some(&action_handler));
                        menu_button.setAction(Some(objc2::sel!(toggleReveal:)));
                    }
                }
            });

            // Set back button action
            userland::BACK_BUTTON.with(|bb| {
                if let Some(back_button) = bb.borrow().as_ref() {
                    unsafe {
                        back_button.setTarget(Some(&action_handler));
                        back_button.setAction(Some(objc2::sel!(navigateBack:)));
                    }
                }
            });

            // Set forward button action
            userland::FORWARD_BUTTON.with(|fb| {
                if let Some(forward_button) = fb.borrow().as_ref() {
                    unsafe {
                        forward_button.setTarget(Some(&action_handler));
                        forward_button.setAction(Some(objc2::sel!(navigateForward:)));
                    }
                }
            });

            // Store action handler to prevent deallocation
            ACTION_HANDLER.with(|ah| *ah.borrow_mut() = Some(action_handler));

            // Store control bar reference
            userland::CONTROL_BAR_VIEW.with(|cb| *cb.borrow_mut() = Some(control_bar.clone()));

            // Add control bar (bottom layer)
            container.addSubview(&control_bar);

            // Control bar: fixed height, width stretches
            control_bar.setAutoresizingMask(
                objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable,
            );

            // Create thumbnail panel (left side of userland)
            let thumbnail_panel = userland::create_thumbnail_panel(content_rect, mtm);
            container.addSubview(&thumbnail_panel);

            // Initialize thumbnail panel content (creates the + button) and wire it up
            userland::update_thumbnail_panel();
            wire_up_new_view_button();

            // Create overlay (floating controls, hidden until view is opened)
            let overlay = userland::create_overlay(content_rect, mtm);
            overlay.setHidden(true);
            container.addSubview(&overlay);

            // Create tab bar (overlay with title, close, hamburger)
            let tab_bar = userland::create_tab_bar(content_rect, mtm);
            tab_bar.setHidden(true);
            container.addSubview(&tab_bar);

            // Wire up tab bar buttons
            ACTION_HANDLER.with(|ah| {
                if let Some(handler) = ah.borrow().as_ref() {
                    // Wire up close button (×) to close the current view
                    userland::TAB_CLOSE_BUTTON.with(|cb| {
                        if let Some(close_btn) = cb.borrow().as_ref() {
                            unsafe {
                                close_btn.setTarget(Some(handler));
                                close_btn.setAction(Some(objc2::sel!(closeCurrentView)));
                            }
                        }
                    });

                    // Wire up hamburger button (☰) to toggle reveal
                    userland::TAB_HAMBURGER_BUTTON.with(|hb| {
                        if let Some(hamburger) = hb.borrow().as_ref() {
                            unsafe {
                                hamburger.setTarget(Some(handler));
                                hamburger.setAction(Some(objc2::sel!(toggleReveal:)));
                            }
                        }
                    });
                }
            });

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

            // Create menu bar with Edit menu (required for Cmd+V paste to work)
            let app = NSApplication::sharedApplication(mtm);
            setup_menu_bar(&app, mtm);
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
// Action Handler (handles button clicks and text field actions)
// ---------------------------------------------------------------------------

thread_local! {
    static ACTION_HANDLER: RefCell<Option<Retained<ActionHandler>>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ActionHandler"]
    pub struct ActionHandler;

    unsafe impl NSObjectProtocol for ActionHandler {}

    impl ActionHandler {
        /// Called when Enter is pressed in the URL input field.
        #[unsafe(method(navigateToUrl:))]
        fn navigate_to_url(&self, _sender: &NSObject) {
            navigate_from_input();
        }

        /// Called when the + button is clicked to create a new view.
        #[unsafe(method(createNewView:))]
        fn create_new_view(&self, _sender: &NSObject) {
            navigate_from_input();
        }

        /// Called when the hamburger button is clicked to toggle reveal.
        #[unsafe(method(toggleReveal:))]
        fn toggle_reveal(&self, _sender: &NSObject) {
            userland::toggle_reveal();
        }

        /// Called when the close button is clicked.
        #[unsafe(method(closeCurrentView))]
        fn close_current_view_action(&self) {
            close_current_view();
        }

        /// Called when the back button is clicked.
        #[unsafe(method(navigateBack:))]
        fn navigate_back_action(&self, _sender: &NSObject) {
            navigate_back();
        }

        /// Called when the forward button is clicked.
        #[unsafe(method(navigateForward:))]
        fn navigate_forward_action(&self, _sender: &NSObject) {
            navigate_forward();
        }
    }
);

impl ActionHandler {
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
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1024.0, 1024.0));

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

    // Set background color to dark (matches userland surface)
    // The document view will have its own background from the colour mode
    let bg_color = objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(0.12, 0.12, 0.12, 1.0);
    window.setBackgroundColor(Some(&bg_color));

    // SAFETY: We manage the window ourselves
    unsafe { window.setReleasedWhenClosed(false) };

    window
}

// ---------------------------------------------------------------------------
// Menu Bar Setup
// ---------------------------------------------------------------------------

/// Set up the application menu bar with Edit menu (required for Cmd+V paste).
fn setup_menu_bar(app: &NSApplication, mtm: MainThreadMarker) {
    use objc2_app_kit::{NSMenu, NSMenuItem};

    // Create main menu bar
    let main_menu = NSMenu::new(mtm);

    // Create Edit menu
    let edit_menu = NSMenu::new(mtm);
    edit_menu.setTitle(&objc2_foundation::NSString::from_str("Edit"));

    // Cut (Cmd+X)
    let cut_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            &objc2_foundation::NSString::from_str("Cut"),
            Some(objc2::sel!(cut:)),
            &objc2_foundation::NSString::from_str("x"),
        )
    };
    edit_menu.addItem(&cut_item);

    // Copy (Cmd+C)
    let copy_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            &objc2_foundation::NSString::from_str("Copy"),
            Some(objc2::sel!(copy:)),
            &objc2_foundation::NSString::from_str("c"),
        )
    };
    edit_menu.addItem(&copy_item);

    // Paste (Cmd+V)
    let paste_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            &objc2_foundation::NSString::from_str("Paste"),
            Some(objc2::sel!(paste:)),
            &objc2_foundation::NSString::from_str("v"),
        )
    };
    edit_menu.addItem(&paste_item);

    // Select All (Cmd+A)
    let select_all_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            &objc2_foundation::NSString::from_str("Select All"),
            Some(objc2::sel!(selectAll:)),
            &objc2_foundation::NSString::from_str("a"),
        )
    };
    edit_menu.addItem(&select_all_item);

    // Create Edit menu item for menu bar and set submenu
    let edit_menu_item = NSMenuItem::new(mtm);
    edit_menu_item.setSubmenu(Some(&edit_menu));

    // Add Edit menu to menu bar
    main_menu.addItem(&edit_menu_item);

    // Set as application menu
    app.setMainMenu(Some(&main_menu));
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

    fade_view
}

/// Update the top fade gradient for the current colour mode.
/// For now, just set a semi-transparent background - gradient can be added later.
fn update_top_fade_gradient(fade_view: &NSView) {
    if let Some(layer) = fade_view.layer() {
        let palette = COLOUR_MODE.with(|m| m.borrow().palette());
        let bg = palette.background;

        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" {
            fn CGColorCreateGenericRGB(red: f64, green: f64, blue: f64, alpha: f64) -> *mut std::ffi::c_void;
        }

        #[link(name = "objc", kind = "dylib")]
        extern "C" {
            fn objc_msgSend(receiver: *mut std::ffi::c_void, sel: *const std::ffi::c_void, ...);
        }

        unsafe {
            // Just set a solid background color for now (simpler, avoids gradient complexity)
            let cg_color = CGColorCreateGenericRGB(bg[0], bg[1], bg[2], 0.9);
            let layer_ptr = &*layer as *const _ as *mut std::ffi::c_void;
            let sel = objc2::sel!(setBackgroundColor:);
            let sel_ptr: *const std::ffi::c_void = std::mem::transmute(sel);
            objc_msgSend(layer_ptr, sel_ptr, cg_color);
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

    // Set scroller knob style based on colour mode (dark knob for light backgrounds)
    let mode = COLOUR_MODE.with(|m| *m.borrow());
    update_scroller_style(&scroll_view, mode);

    scroll_view
}

/// Update the scroller knob style for the given colour mode.
fn update_scroller_style(scroll_view: &NSScrollView, mode: ColourMode) {
    // NSScrollerKnobStyleDark = 1, NSScrollerKnobStyleLight = 2
    let knob_style: isize = match mode {
        ColourMode::Light => 1,      // Dark knob on light background
        ColourMode::Dark => 2,       // Light knob on dark background
        ColourMode::HighContrast => 2, // Light knob on black background
    };
    unsafe {
        let _: () = objc2::msg_send![scroll_view, setScrollerKnobStyle: knob_style];
    }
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
// Document View Creation (lazy)
// ---------------------------------------------------------------------------

/// Create the document view (scroll view + text view + fade) if it doesn't exist.
/// The document view is disposable - the userland is the persistent control surface.
fn ensure_document_view_exists() {
    // If view exists but is hidden, just show it
    if SCROLL_VIEW.with(|sv| sv.borrow().is_some()) {
        SCROLL_VIEW.with(|sv| {
            if let Some(scroll_view) = sv.borrow().as_ref() {
                scroll_view.setHidden(false);
            }
        });
        TOP_FADE_VIEW.with(|tv| {
            if let Some(fade_view) = tv.borrow().as_ref() {
                fade_view.setHidden(false);
            }
        });
        // Hide userland elements (view covers them)
        hide_userland_for_view();
        VIEW_CREATED.with(|v| v.set(true));
        return;
    }

    // Check if already created and visible
    if VIEW_CREATED.with(|v| v.get()) {
        return;
    }

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };

    WINDOW.with(|w| {
        if let Some(window) = w.borrow().as_ref() {
            if let Some(content_view) = window.contentView() {
                let content_rect = content_view.frame();

                // Create scroll view covering entire window (view covers userland)
                let scroll_rect = NSRect::new(
                    NSPoint::new(0.0, 0.0),
                    NSSize::new(content_rect.size.width, content_rect.size.height),
                );
                let scroll_view = create_scroll_view(scroll_rect, mtm);
                let text_view = create_text_view(&scroll_view, mtm);

                // Store views
                TEXT_VIEW.with(|tv| *tv.borrow_mut() = Some(text_view));
                SCROLL_VIEW.with(|sv| *sv.borrow_mut() = Some(scroll_view.clone()));

                // Add scroll view on top of userland elements
                content_view.addSubview(&scroll_view);

                // Create and add top fade gradient
                let fade_view = create_top_fade_view(content_rect, mtm);
                content_view.addSubview(&fade_view);
                TOP_FADE_VIEW.with(|tv| *tv.borrow_mut() = Some(fade_view.clone()));

                // Set autoresizing masks
                scroll_view.setAutoresizingMask(
                    objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
                        | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
                );
                fade_view.setAutoresizingMask(
                    objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
                        | objc2_app_kit::NSAutoresizingMaskOptions::ViewMinYMargin,
                );

                // Hide userland elements (view covers them)
                hide_userland_for_view();

                VIEW_CREATED.with(|v| v.set(true));

                // Initial text container sizing
                update_text_container_width();
            }
        }
    });
}

/// Hide userland elements when view is expanded (view covers the userland).
fn hide_userland_for_view() {
    // Hide control bar
    userland::CONTROL_BAR_VIEW.with(|cb| {
        if let Some(bar) = cb.borrow().as_ref() {
            bar.setHidden(true);
        }
    });

    // Hide thumbnail panel (the + button is inside it)
    userland::THUMBNAIL_PANEL.with(|tp| {
        if let Some(panel) = tp.borrow().as_ref() {
            panel.setHidden(true);
        }
    });

    // Show the overlay (tab bar with title + close + hamburger) and bring to front
    userland::TAB_BAR_VIEW.with(|tv| {
        if let Some(tab_bar) = tv.borrow().as_ref() {
            tab_bar.setHidden(false);
            // Bring to front by removing and re-adding
            if let Some(superview) = unsafe { tab_bar.superview() } {
                tab_bar.removeFromSuperview();
                superview.addSubview(tab_bar);
            }
        }
    });

    // Update state
    userland::STATE.with(|s| {
        let mut state = s.borrow_mut();
        state.revealed = false;
    });
}

/// Show userland elements when view is closed or userland is revealed.
fn show_userland() {
    // Show control bar
    userland::CONTROL_BAR_VIEW.with(|cb| {
        if let Some(bar) = cb.borrow().as_ref() {
            bar.setHidden(false);
        }
    });

    // Show thumbnail panel (includes the + button)
    userland::THUMBNAIL_PANEL.with(|tp| {
        if let Some(panel) = tp.borrow().as_ref() {
            panel.setHidden(false);
        }
    });

    // Update thumbnail panel content and wire up button
    userland::update_thumbnail_panel();
    wire_up_new_view_button();

    // Update state
    userland::STATE.with(|s| {
        let mut state = s.borrow_mut();
        state.revealed = true;
    });
}

/// Wire up the new view button's action to the action handler.
fn wire_up_new_view_button() {
    ACTION_HANDLER.with(|ah| {
        if let Some(handler) = ah.borrow().as_ref() {
            userland::NEW_VIEW_BUTTON.with(|b| {
                if let Some(button) = b.borrow().as_ref() {
                    unsafe {
                        button.setTarget(Some(handler));
                        button.setAction(Some(objc2::sel!(createNewView:)));
                    }
                }
            });
        }
    });
}

// ---------------------------------------------------------------------------
// Userland Delegations
// ---------------------------------------------------------------------------

/// Check if side panel is open.
pub(crate) fn is_side_panel_open() -> bool {
    userland::is_side_panel_open()
}

/// Toggle side panel visibility.
pub(crate) fn toggle_side_panel() {
    userland::toggle_side_panel()
}

/// Update the status panel (call after font scale or colour mode changes).
pub(crate) fn refresh_status_panel() {
    userland::refresh_status_panel()
}

/// Set the URL displayed in the URL input field.
fn set_url(url: &str) {
    CURRENT_URL.with(|u| *u.borrow_mut() = url.to_string());
    userland::set_url(url);
}

/// Close the current view (called when X is clicked on tab bar via ObjC selector).
#[allow(dead_code)]  // Called via ObjC runtime selector
pub(crate) fn close_current_view() {
    // Hide the document view
    SCROLL_VIEW.with(|sv| {
        if let Some(scroll_view) = sv.borrow().as_ref() {
            scroll_view.setHidden(true);
        }
    });

    // Hide top fade
    TOP_FADE_VIEW.with(|tv| {
        if let Some(fade_view) = tv.borrow().as_ref() {
            fade_view.setHidden(true);
        }
    });

    // Hide overlay (tab bar)
    userland::set_tab_bar_visible(false);

    // Clear current document
    CURRENT_DOCUMENT.with(|d| *d.borrow_mut() = None);

    // Clear URL display
    userland::set_url("");

    // Mark view as not visible (but keep it allocated for reuse)
    VIEW_CREATED.with(|v| v.set(false));

    // Update userland state - close the view
    userland::STATE.with(|s| {
        let mut state = s.borrow_mut();
        if let Some(id) = state.active_view_id {
            state.close_view(id);
        }
    });

    // Show userland (control bar, thumbnail panel, new view button)
    show_userland();

    // Update thumbnail panel to reflect closed view
    userland::update_thumbnail_panel();
}

// ---------------------------------------------------------------------------
// URL Input Handling
// ---------------------------------------------------------------------------

/// Navigate to the URL currently in the input field.
/// Called when user presses Enter in the URL field.
pub(crate) fn navigate_from_input() {
    let url = userland::get_url();
    if !url.is_empty() {
        navigate_to(&url);
    }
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

            // Find and update scroll view in container
            if let Some(content_view) = window.contentView() {
                let subviews = content_view.subviews();
                for i in 0..subviews.len() {
                    let subview = subviews.objectAtIndex(i);
                    // Check if this is the scroll view (positioned above userland bar)
                    if subview.frame().origin.y > 0.0 {
                        if let Some(scroll_view) = subview.downcast_ref::<NSScrollView>() {
                            scroll_view.setBackgroundColor(&bg_color);
                            update_scroller_style(scroll_view, mode);
                            break;
                        }
                    }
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
    TOP_FADE_VIEW.with(|tv| {
        if let Some(fade_view) = tv.borrow().as_ref() {
            update_top_fade_gradient(fade_view);
        }
    });
}

/// Configure link text attributes with the given palette.
/// Links use Tufte color (dark red) without underline - cursor changes to pointer on hover.
fn configure_link_appearance_with_palette(text_view: &ReaderTextView, palette: &ColourPalette) {
    let link_color = palette.link_color();

    unsafe {
        let dict: *mut objc2::runtime::AnyObject = objc2::msg_send![
            objc2::class!(NSMutableDictionary),
            new
        ];

        // Color only - no underline (Tufte style)
        let _: () = objc2::msg_send![
            dict,
            setObject: &*link_color,
            forKey: objc2_app_kit::NSForegroundColorAttributeName
        ];

        // Set cursor to pointing hand when hovering over links
        let pointing_hand = objc2_app_kit::NSCursor::pointingHandCursor();
        let _: () = objc2::msg_send![
            dict,
            setObject: &*pointing_hand,
            forKey: objc2_app_kit::NSCursorAttributeName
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

    // Ensure the document view exists (lazy creation)
    ensure_document_view_exists();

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

            // Scroll to top of new document
            let scroll_view: Option<Retained<NSScrollView>> =
                unsafe { objc2::msg_send![text_view, enclosingScrollView] };
            if let Some(sv) = scroll_view {
                let clip_view = sv.contentView();
                let origin = clip_view.bounds().origin;
                clip_view.setBoundsOrigin(NSPoint::new(origin.x, 0.0));
                sv.reflectScrolledClipView(&clip_view);
            }

            // Update window title and tab bar
            if !doc.title.is_empty() {
                WINDOW.with(|w| {
                    if let Some(window) = w.borrow().as_ref() {
                        let title = objc2_foundation::NSString::from_str(&doc.title);
                        window.setTitle(&title);
                    }
                });

                // Update and show tab bar
                userland::update_tab_title(&doc.title);
                userland::set_tab_bar_visible(true);
            }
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

    let font_names = ["ET Book Roman", "ET Book Bold", "ET Book Italic", "Phosphor Light"];
    let font_storages = [&ETBOOK_ROMAN, &ETBOOK_BOLD, &ETBOOK_ITALIC, &PHOSPHOR_LIGHT_FONT];

    for (i, font_data) in [ET_BOOK_ROMAN, ET_BOOK_BOLD, ET_BOOK_ITALIC, PHOSPHOR_LIGHT].iter().enumerate() {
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

    // Check for URL argument - if none, start with empty state
    let uri = std::env::args().nth(1);

    // Create channel for document delivery
    let (tx, rx) = mpsc::channel::<Document>();
    DOCUMENT_SENDER.set(tx).ok();

    // Only load URL if provided as argument
    if let Some(uri) = uri {
        // Store initial URL for display and add to history
        CURRENT_URL.with(|u| *u.borrow_mut() = uri.clone());
        HISTORY.with(|h| h.borrow_mut().push(uri.clone()));
        HISTORY_INDEX.with(|i| i.set(0));

        eprintln!("Resolving {uri}...");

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
    } else {
        eprintln!("No URL provided - starting with empty state");
        eprintln!("Enter a URL in the address bar to load content");
    }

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
