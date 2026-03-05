//! Keyboard navigation for the reader.
//!
//! Provides vim-style navigation:
//! - J/K or Arrow Down/Up: scroll by line
//! - H/L or Shift+Tab/Tab: jump to previous/next heading
//! - Space/Shift+Space: page down/up
//! - Home/End or gg/G: jump to top/bottom
//! - Escape: scroll to top
//! - Cmd+T: cycle colour mode (Light → Dark → High Contrast)
//! - Cmd++/Cmd+=: increase font size (up to 200%)
//! - Cmd+-: decrease font size (down to 50%)
//! - Cmd+0: reset font size to 100%
//! - Cmd+[: navigate back in history
//! - Cmd+]: navigate forward in history
//! - Cmd+B: toggle side panel (bookmarks/history/settings)
//! - Cmd+U: toggle userland visibility
//! - Cmd+Return: navigate to URL in input field
//! - Escape: close side panel (if open)
//!
//! Also handles link clicks and hover effects:
//! - Wikipedia internal links (/wiki/...) navigate within the app
//! - External links open in the default browser
//! - Links show underline on hover

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, AllocAnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSScrollView, NSTextView, NSWorkspace};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRange, NSRect, NSString, NSURL};

// ---------------------------------------------------------------------------
// Hover state tracking
// ---------------------------------------------------------------------------

// Track the currently hovered link range for underline effect.
thread_local! {
    static HOVERED_LINK_RANGE: RefCell<Option<NSRange>> = const { RefCell::new(None) };
}

/// Scroll amount for single-line scroll (J/K, arrows)
const SCROLL_LINE: f64 = 40.0;

/// Page scroll factor (fraction of visible height)
const SCROLL_PAGE_FACTOR: f64 = 0.85;

// ---------------------------------------------------------------------------
// Custom TextView with keyboard handling
// ---------------------------------------------------------------------------

define_class!(
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReaderTextView"]
    pub struct ReaderTextView;

    unsafe impl NSObjectProtocol for ReaderTextView {}

    #[allow(non_snake_case)]
    impl ReaderTextView {
        /// Override keyDown to handle our navigation keys.
        #[unsafe(method(keyDown:))]
        fn keyDown(&self, event: &objc2_app_kit::NSEvent) {
            let chars = event.charactersIgnoringModifiers();
            let chars_str = chars.map(|s| s.to_string()).unwrap_or_default();
            let modifiers = event.modifierFlags();
            let has_shift = modifiers.contains(objc2_app_kit::NSEventModifierFlags::Shift);
            let has_cmd = modifiers.contains(objc2_app_kit::NSEventModifierFlags::Command);

            // Get the enclosing scroll view for scrolling operations
            let scroll_view: Option<Retained<NSScrollView>> =
                unsafe { msg_send![self, enclosingScrollView] };

            match chars_str.as_str() {
                // J/K: line scroll (vim style)
                "j" if !has_cmd => {
                    if let Some(sv) = &scroll_view {
                        scroll_by(sv, SCROLL_LINE);
                    }
                }
                "k" if !has_cmd => {
                    if let Some(sv) = &scroll_view {
                        scroll_by(sv, -SCROLL_LINE);
                    }
                }

                // H/L: heading navigation (previous/next)
                "h" if !has_cmd => {
                    crate::jump_to_previous_heading();
                }
                "l" if !has_cmd => {
                    crate::jump_to_next_heading();
                }

                // Space: page scroll
                " " => {
                    if let Some(sv) = &scroll_view {
                        let visible_height = sv.contentView().bounds().size.height;
                        let delta = visible_height * SCROLL_PAGE_FACTOR;
                        if has_shift {
                            scroll_by(sv, -delta);
                        } else {
                            scroll_by(sv, delta);
                        }
                    }
                }

                // Arrow keys
                "\u{F701}" => {
                    // Down arrow (NSDownArrowFunctionKey)
                    if let Some(sv) = &scroll_view {
                        scroll_by(sv, SCROLL_LINE);
                    }
                }
                "\u{F700}" => {
                    // Up arrow (NSUpArrowFunctionKey)
                    if let Some(sv) = &scroll_view {
                        scroll_by(sv, -SCROLL_LINE);
                    }
                }

                // Page Up/Down
                "\u{F72C}" => {
                    // Page Down (NSPageDownFunctionKey)
                    if let Some(sv) = &scroll_view {
                        let visible_height = sv.contentView().bounds().size.height;
                        scroll_by(sv, visible_height * SCROLL_PAGE_FACTOR);
                    }
                }
                "\u{F72B}" => {
                    // Page Up (NSPageUpFunctionKey)
                    if let Some(sv) = &scroll_view {
                        let visible_height = sv.contentView().bounds().size.height;
                        scroll_by(sv, -visible_height * SCROLL_PAGE_FACTOR);
                    }
                }

                // Home/End
                "\u{F729}" => {
                    // Home (NSHomeFunctionKey)
                    if let Some(sv) = &scroll_view {
                        scroll_to_top(sv);
                    }
                }
                "\u{F72D}" => {
                    // End (NSEndFunctionKey)
                    if let Some(sv) = &scroll_view {
                        scroll_to_bottom(sv);
                    }
                }

                // Escape: close side panel if open, otherwise scroll to top
                "\u{1B}" => {
                    if crate::is_side_panel_open() {
                        crate::toggle_side_panel();
                    } else if let Some(sv) = &scroll_view {
                        scroll_to_top(sv);
                    }
                }

                // G: go to bottom (vim style)
                "G" if !has_cmd => {
                    if let Some(sv) = &scroll_view {
                        scroll_to_bottom(sv);
                    }
                }

                // gg would require tracking previous key, skip for now
                // Tab/Shift+Tab for heading navigation
                "\t" => {
                    if has_shift {
                        crate::jump_to_previous_heading();
                    } else {
                        crate::jump_to_next_heading();
                    }
                }

                // Cmd+T: cycle colour mode
                "t" if has_cmd => {
                    crate::cycle_colour_mode();
                }

                // Cmd++/Cmd+=: increase font scale
                "+" | "=" if has_cmd => {
                    crate::increase_font_scale();
                }

                // Cmd+-: decrease font scale
                "-" if has_cmd => {
                    crate::decrease_font_scale();
                }

                // Cmd+0: reset font scale to 100%
                "0" if has_cmd => {
                    crate::reset_font_scale();
                }

                // Cmd+[: navigate back
                "[" if has_cmd => {
                    crate::navigate_back();
                }

                // Cmd+]: navigate forward
                "]" if has_cmd => {
                    crate::navigate_forward();
                }

                // Cmd+B: toggle side panel (bookmarks/history/settings)
                "b" if has_cmd => {
                    crate::toggle_side_panel();
                }

                // Cmd+U: toggle userland visibility (distraction-free mode)
                "u" if has_cmd => {
                    crate::userland::toggle_userland_visibility();
                }

                // Cmd+Return or Cmd+Enter: navigate to URL in input field
                "\r" if has_cmd => {
                    crate::navigate_from_input();
                }

                // Pass unhandled keys to super
                _ => unsafe {
                    let _: () = msg_send![super(self), keyDown: event];
                },
            }
        }

        /// Accept first responder to receive key events.
        #[unsafe(method(acceptsFirstResponder))]
        fn acceptsFirstResponder(&self) -> bool {
            true
        }

        /// Set up mouse tracking for the entire view.
        #[unsafe(method(updateTrackingAreas))]
        fn updateTrackingAreas(&self) {
            // Call super first
            unsafe {
                let _: () = msg_send![super(self), updateTrackingAreas];
            }

            // Remove old tracking areas
            let tracking_areas: Retained<objc2_foundation::NSArray<objc2_app_kit::NSTrackingArea>> =
                unsafe { msg_send![self, trackingAreas] };
            for i in 0..tracking_areas.len() {
                let area = tracking_areas.objectAtIndex(i);
                unsafe {
                    let _: () = msg_send![self, removeTrackingArea: &*area];
                }
            }

            // Add new tracking area covering entire bounds
            let bounds = self.bounds();
            let options = objc2_app_kit::NSTrackingAreaOptions::MouseMoved
                | objc2_app_kit::NSTrackingAreaOptions::ActiveInKeyWindow
                | objc2_app_kit::NSTrackingAreaOptions::InVisibleRect;

            let tracking_area = unsafe {
                objc2_app_kit::NSTrackingArea::initWithRect_options_owner_userInfo(
                    objc2_app_kit::NSTrackingArea::alloc(),
                    bounds,
                    options,
                    Some(self),
                    None,
                )
            };

            unsafe {
                let _: () = msg_send![self, addTrackingArea: &*tracking_area];
            }
        }

        /// Handle mouse movement to detect hovering over links.
        #[unsafe(method(mouseMoved:))]
        fn mouseMoved(&self, event: &objc2_app_kit::NSEvent) {
            // Get mouse location in view coordinates
            let window_point = event.locationInWindow();
            let view_point: NSPoint = unsafe { msg_send![self, convertPoint: window_point, fromView: std::ptr::null::<objc2_app_kit::NSView>()] };

            // Get character index at mouse position
            let layout_manager = unsafe { self.layoutManager() };
            let text_container = unsafe { self.textContainer() };

            if let (Some(layout_manager), Some(text_container)) = (layout_manager, text_container) {
                // Adjust point for text container inset
                let inset = self.textContainerInset();
                let container_point = NSPoint::new(view_point.x - inset.width, view_point.y - inset.height);

                // Get character index at point
                let char_index: usize = unsafe {
                    msg_send![&layout_manager, characterIndexForPoint: container_point, inTextContainer: &*text_container, fractionOfDistanceBetweenInsertionPoints: std::ptr::null_mut::<f64>()]
                };

                // Check if there's a link at this index
                let text_storage = unsafe { self.textStorage() };
                if let Some(text_storage) = text_storage {
                    let length = text_storage.length();
                    if char_index < length {
                        // Get link attribute at this index
                        let mut effective_range = NSRange::new(0, 0);
                        let link_attr: *mut AnyObject = unsafe {
                            msg_send![&text_storage, attribute: objc2_app_kit::NSLinkAttributeName, atIndex: char_index, effectiveRange: &mut effective_range]
                        };

                        if !link_attr.is_null() {
                            // Mouse is over a link - add underline if not already there
                            let current_range = HOVERED_LINK_RANGE.with(|r| *r.borrow());
                            if current_range != Some(effective_range) {
                                // Remove old underline
                                if let Some(old_range) = current_range {
                                    remove_underline_from_range(&text_storage, old_range);
                                }
                                // Add new underline
                                add_underline_to_range(&text_storage, effective_range);
                                HOVERED_LINK_RANGE.with(|r| *r.borrow_mut() = Some(effective_range));
                            }
                        } else {
                            // Mouse is not over a link - remove any existing underline
                            let current_range = HOVERED_LINK_RANGE.with(|r| r.borrow_mut().take());
                            if let Some(old_range) = current_range {
                                remove_underline_from_range(&text_storage, old_range);
                            }
                        }
                    } else {
                        // Mouse is outside text - remove any existing underline
                        let current_range = HOVERED_LINK_RANGE.with(|r| r.borrow_mut().take());
                        if let Some(old_range) = current_range {
                            remove_underline_from_range(&text_storage, old_range);
                        }
                    }
                }
            }

            // Call super
            unsafe {
                let _: () = msg_send![super(self), mouseMoved: event];
            }
        }

        /// Handle link clicks. This is called when user clicks a link in the text view.
        #[unsafe(method(clickedOnLink:atIndex:))]
        fn clickedOnLink(&self, link: &AnyObject, _char_index: usize) {
            // The link parameter is typically an NSURL
            // Try to get its absoluteString
            let url_string: Option<Retained<NSString>> =
                unsafe { msg_send![link, absoluteString] };

            if let Some(url_string) = url_string {
                let url_str = url_string.to_string();

                // Check if this is a Wikipedia internal link
                if url_str.starts_with("/wiki/") {
                    // Convert to full Wikipedia URL
                    let full_url = format!("https://en.wikipedia.org{}", url_str);
                    crate::navigate_to(&full_url);
                } else if url_str.starts_with("https://en.wikipedia.org/wiki/")
                    || url_str.starts_with("https://wikipedia.org/wiki/")
                {
                    // Already a full Wikipedia URL, navigate within app
                    crate::navigate_to(&url_str);
                } else {
                    // External link - open in default browser
                    let workspace = NSWorkspace::sharedWorkspace();
                    let ns_url_str = NSString::from_str(&url_str);
                    if let Some(url) = NSURL::URLWithString(&ns_url_str) {
                        unsafe {
                            // openURL: returns BOOL
                            let _: bool = msg_send![&workspace, openURL: &*url];
                        }
                    }
                }
            }
        }
    }
);

impl ReaderTextView {
    /// Create a new ReaderTextView with the given frame.
    pub fn new_with_frame(frame: NSRect, mtm: MainThreadMarker) -> Retained<Self> {
        unsafe {
            let obj: Retained<Self> = msg_send![mtm.alloc::<Self>(), initWithFrame: frame];
            obj
        }
    }
}

// ---------------------------------------------------------------------------
// Hover underline helpers
// ---------------------------------------------------------------------------

/// Add underline to the specified range in the text storage.
fn add_underline_to_range(text_storage: &objc2_app_kit::NSTextStorage, range: NSRange) {
    let underline_style = objc2_foundation::NSNumber::new_i64(1); // NSUnderlineStyleSingle
    unsafe {
        let _: () = msg_send![
            text_storage,
            addAttribute: objc2_app_kit::NSUnderlineStyleAttributeName,
            value: &*underline_style,
            range: range
        ];
    }
}

/// Remove underline from the specified range in the text storage.
fn remove_underline_from_range(text_storage: &objc2_app_kit::NSTextStorage, range: NSRange) {
    unsafe {
        let _: () = msg_send![
            text_storage,
            removeAttribute: objc2_app_kit::NSUnderlineStyleAttributeName,
            range: range
        ];
    }
}

// ---------------------------------------------------------------------------
// Scroll helpers with animation
// ---------------------------------------------------------------------------

/// Animation duration for scroll operations (seconds)
const SCROLL_ANIMATION_DURATION: f64 = 0.15;

/// Scroll the content by the given delta (positive = down, negative = up).
/// Uses smooth animated scrolling.
fn scroll_by(scroll_view: &NSScrollView, delta: f64) {
    let clip_view = scroll_view.contentView();
    let current_origin = clip_view.bounds().origin;
    let doc_view = scroll_view.documentView();

    if let Some(doc) = doc_view {
        let doc_height = doc.frame().size.height;
        let visible_height = clip_view.bounds().size.height;
        let max_y = (doc_height - visible_height).max(0.0);

        let new_y = (current_origin.y + delta).clamp(0.0, max_y);
        let new_origin = NSPoint::new(current_origin.x, new_y);

        animate_scroll_to(scroll_view, &clip_view, new_origin);
    }
}

/// Scroll to the top of the document with animation.
fn scroll_to_top(scroll_view: &NSScrollView) {
    let clip_view = scroll_view.contentView();
    let current_origin = clip_view.bounds().origin;
    let new_origin = NSPoint::new(current_origin.x, 0.0);

    animate_scroll_to(scroll_view, &clip_view, new_origin);
}

/// Scroll to the bottom of the document with animation.
fn scroll_to_bottom(scroll_view: &NSScrollView) {
    let clip_view = scroll_view.contentView();
    let current_origin = clip_view.bounds().origin;
    let doc_view = scroll_view.documentView();

    if let Some(doc) = doc_view {
        let doc_height = doc.frame().size.height;
        let visible_height = clip_view.bounds().size.height;
        let max_y = (doc_height - visible_height).max(0.0);
        let new_origin = NSPoint::new(current_origin.x, max_y);

        animate_scroll_to(scroll_view, &clip_view, new_origin);
    }
}

/// Animate scroll to a new origin point using NSAnimationContext.
fn animate_scroll_to(
    scroll_view: &NSScrollView,
    clip_view: &objc2_app_kit::NSClipView,
    new_origin: NSPoint,
) {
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
        func_duration(context, sel_duration_ptr, SCROLL_ANIMATION_DURATION);

        // Set timing function (ease-out for natural deceleration)
        let timing_class = objc2::class!(CAMediaTimingFunction);
        let timing_class_ptr = timing_class as *const _ as *mut std::ffi::c_void;
        let ease_out_name = NSString::from_str("easeOut");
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

        // Get animator proxy from clip view
        let sel_animator = objc2::sel!(animator);
        let sel_animator_ptr: *const std::ffi::c_void = std::mem::transmute(sel_animator);
        let clip_view_ptr = clip_view as *const _ as *mut std::ffi::c_void;
        let animator = func_get(clip_view_ptr, sel_animator_ptr);

        // Set bounds origin on animator
        let sel_set_bounds = objc2::sel!(setBoundsOrigin:);
        let sel_set_bounds_ptr: *const std::ffi::c_void = std::mem::transmute(sel_set_bounds);
        let func_set_origin: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_void, NSPoint) =
            std::mem::transmute(objc_msgSend as *const ());
        func_set_origin(animator, sel_set_bounds_ptr, new_origin);

        // End grouping
        let sel_end = objc2::sel!(endGrouping);
        let sel_end_ptr: *const std::ffi::c_void = std::mem::transmute(sel_end);
        objc_msgSend(context_class_ptr, sel_end_ptr);
    }

    // Reflect the scroll (will update scrollers)
    scroll_view.reflectScrolledClipView(clip_view);
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scroll_constants() {
        assert!(SCROLL_LINE > 0.0);
        assert!(SCROLL_PAGE_FACTOR > 0.0);
        assert!(SCROLL_PAGE_FACTOR < 1.0);
    }
}
