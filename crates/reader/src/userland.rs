//! Userland layer — user's interface to the protocol layer.
//!
//! Status bar, URL entry, protocol selector, dropup menu, navigation history,
//! per-protocol text memory, and bar height animation.

use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

pub(crate) const REGISTERED_SCHEMES: &[&str] = &["hello", "https", "claude", "openai"];
pub(crate) const MULTILINE_SCHEMES: &[&str] = &["claude", "openai"];

pub(crate) const STATUS_BAR_HEIGHT_SINGLE: f32 = 41.0;
pub(crate) const STATUS_BAR_HEIGHT_MULTI: f32 = 130.0;
pub(crate) const STATUS_BAR_PADDING: f32 = 9.0;
pub(crate) const STATUS_BAR_GUTTER: f32 = 12.0;
pub(crate) const STATUS_BAR_INSET: f32 = 10.0;

pub(crate) const NAV_BUTTON_SIZE: f32 = 24.0;
pub(crate) const NAV_BUTTON_GAP: f32 = 4.0;
pub(crate) const WALLETS_BUTTON_SIZE: f32 = 28.0;

pub(crate) const PROTOCOL_SELECTOR_PAD_H: f32 = 8.0;
pub(crate) const PROTOCOL_SELECTOR_GAP: f32 = 8.0;
pub(crate) const PROGRESS_BAR_HEIGHT: f32 = 2.0;

pub(crate) const BAR_HEIGHT_ANIM_DURATION: f32 = 0.30;
pub(crate) const CURSOR_BLINK_INTERVAL: f32 = 0.53;
pub(crate) const CURSOR_WIDTH: f32 = 1.5;

pub(crate) const DROPUP_ANIM_DURATION: f32 = 0.20;
pub(crate) const DROPUP_ITEM_HEIGHT: f32 = 32.0;
pub(crate) const DROPUP_PADDING: f32 = 6.0;
pub(crate) const DROPUP_CORNER_RADIUS: f32 = 10.0;

const HISTORY_MAX: usize = 100;

// ---------------------------------------------------------------------------
// Input editing
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum InputFocus {
    Unfocused,
    Focused,
}

pub(crate) struct InputState {
    pub(crate) text: String,
    /// Byte offset into `text`, always on a char boundary.
    pub(crate) cursor: usize,
    pub(crate) original_text: String,
    pub(crate) focus: InputFocus,
    pub(crate) cursor_blink_start: std::time::Instant,
}

impl InputState {
    fn new() -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            original_text: String::new(),
            focus: InputFocus::Unfocused,
            cursor_blink_start: std::time::Instant::now(),
        }
    }
}

// ---------------------------------------------------------------------------
// Dropup menu
// ---------------------------------------------------------------------------

pub(crate) struct DropupMenu {
    pub(crate) open: bool,
    pub(crate) hovered_index: Option<usize>,
    pub(crate) anim: Option<DropupAnimation>,
}

impl DropupMenu {
    fn new() -> Self {
        Self {
            open: false,
            hovered_index: None,
            anim: None,
        }
    }
}

pub(crate) struct DropupAnimation {
    pub(crate) start: std::time::Instant,
    pub(crate) from: f32,
    pub(crate) to: f32,
}

// ---------------------------------------------------------------------------
// Bar height animation
// ---------------------------------------------------------------------------

pub(crate) struct BarHeightAnimation {
    pub(crate) start: std::time::Instant,
    pub(crate) from: f32,
    pub(crate) to: f32,
}

impl BarHeightAnimation {
    /// Returns the interpolated height, or `None` if the animation is complete.
    pub(crate) fn tick(&self) -> Option<f32> {
        let elapsed = self.start.elapsed().as_secs_f32();
        if elapsed >= BAR_HEIGHT_ANIM_DURATION {
            return None;
        }
        let t = elapsed / BAR_HEIGHT_ANIM_DURATION;
        let ease = 1.0 - (1.0 - t).powi(3);
        Some(self.from + (self.to - self.from) * ease)
    }
}

// ---------------------------------------------------------------------------
// Navigation history
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum NavButton {
    Back,
    Forward,
}

#[derive(Clone)]
pub(crate) struct HistoryEntry {
    pub(crate) uri: String,
    pub(crate) document: wallets_core::Document,
    pub(crate) scroll_offset: f32,
}

pub(crate) struct NavigationHistory {
    pub(crate) back: Vec<HistoryEntry>,
    pub(crate) forward: Vec<HistoryEntry>,
}

impl NavigationHistory {
    fn new() -> Self {
        Self {
            back: Vec::new(),
            forward: Vec::new(),
        }
    }

    pub(crate) fn push(&mut self, entry: HistoryEntry) {
        self.back.push(entry);
        if self.back.len() > HISTORY_MAX {
            self.back.remove(0);
        }
        self.forward.clear();
    }

    pub(crate) fn go_back(&mut self, current: HistoryEntry) -> Option<HistoryEntry> {
        let entry = self.back.pop()?;
        self.forward.push(current);
        Some(entry)
    }

    pub(crate) fn go_forward(&mut self, current: HistoryEntry) -> Option<HistoryEntry> {
        let entry = self.forward.pop()?;
        self.back.push(current);
        if self.back.len() > HISTORY_MAX {
            self.back.remove(0);
        }
        Some(entry)
    }

    pub(crate) fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub(crate) fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Userland state
// ---------------------------------------------------------------------------

pub(crate) struct UserlandState {
    pub(crate) uri: String,
    pub(crate) is_loading: bool,
    pub(crate) load_start: std::time::Instant,
    pub(crate) history: NavigationHistory,
    pub(crate) nav_button_hover: Option<NavButton>,
    pub(crate) nav_button_pressed: Option<NavButton>,
    pub(crate) input: InputState,
    pub(crate) protocol_texts: HashMap<String, String>,
    pub(crate) dropup: DropupMenu,
    pub(crate) status_bar_height: f32,
    pub(crate) bar_height_anim: Option<BarHeightAnimation>,
}

impl UserlandState {
    pub(crate) fn new(uri: String) -> Self {
        Self {
            uri,
            is_loading: false,
            load_start: std::time::Instant::now(),
            history: NavigationHistory::new(),
            nav_button_hover: None,
            nav_button_pressed: None,
            input: InputState::new(),
            protocol_texts: HashMap::new(),
            dropup: DropupMenu::new(),
            status_bar_height: STATUS_BAR_HEIGHT_SINGLE,
            bar_height_anim: None,
        }
    }

    // -----------------------------------------------------------------------
    // State queries
    // -----------------------------------------------------------------------

    pub(crate) fn current_scheme(&self) -> &str {
        self.uri.split("://").next().unwrap_or("")
    }

    pub(crate) fn is_multiline_scheme(&self) -> bool {
        MULTILINE_SCHEMES.contains(&self.current_scheme())
    }

    pub(crate) fn target_bar_height(&self) -> f32 {
        if self.is_multiline_scheme() {
            STATUS_BAR_HEIGHT_MULTI
        } else {
            STATUS_BAR_HEIGHT_SINGLE
        }
    }

    pub(crate) fn status_url_text(&self) -> String {
        if self.input.focus == InputFocus::Focused {
            return self.input.text.clone();
        }
        let display = match self.uri.split_once("://") {
            Some((_, rest)) => rest,
            None => &self.uri,
        };
        if self.is_loading {
            format!("{} \u{2026}", display)
        } else {
            display.to_string()
        }
    }

    pub(crate) fn status_info_text(
        &self,
        colour_mode_name: &str,
        font_scale: f32,
        document_status: Option<&str>,
    ) -> String {
        let scale_pct = (font_scale * 100.0).round() as u32;
        if self.is_loading {
            format!("Loading \u{00b7} {} \u{00b7} {}%", colour_mode_name, scale_pct)
        } else {
            let status_code = document_status.unwrap_or("");
            format!(
                "{} \u{00b7} {} \u{00b7} {}%",
                status_code, colour_mode_name, scale_pct
            )
        }
    }

    /// Base domain for the current URI (scheme + host), used to distinguish
    /// internal vs external links when rendering.
    pub(crate) fn source_base(&self) -> &str {
        self.uri
            .find("://")
            .and_then(|i| {
                self.uri[i + 3..]
                    .find('/')
                    .map(|j| &self.uri[..i + 3 + j])
            })
            .unwrap_or(&self.uri)
    }

    // -----------------------------------------------------------------------
    // Input editing
    // -----------------------------------------------------------------------

    pub(crate) fn focus_input(&mut self) {
        let scheme = self.current_scheme().to_string();
        let path = self
            .uri
            .split_once("://")
            .map(|(_, p)| p)
            .unwrap_or("")
            .to_string();
        self.input.original_text = path.clone();
        self.input.text = self
            .protocol_texts
            .get(&scheme)
            .cloned()
            .unwrap_or(path);
        self.input.cursor = self.input.text.len();
        self.input.focus = InputFocus::Focused;
        self.input.cursor_blink_start = std::time::Instant::now();
    }

    /// Returns `Some(uri)` to navigate to when submitting, `None` when cancelling.
    pub(crate) fn unfocus_input(&mut self, submit: bool) -> Option<String> {
        self.input.focus = InputFocus::Unfocused;
        if submit {
            let scheme = self.current_scheme().to_string();
            self.protocol_texts
                .insert(scheme.clone(), self.input.text.clone());
            let uri = format!("{}://{}", scheme, self.input.text);
            Some(uri)
        } else {
            None
        }
    }

    pub(crate) fn input_insert_char(&mut self, ch: char) {
        self.input.text.insert(self.input.cursor, ch);
        self.input.cursor += ch.len_utf8();
        self.input.cursor_blink_start = std::time::Instant::now();
    }

    pub(crate) fn input_backspace(&mut self) {
        if self.input.cursor > 0 {
            let prev = self.input.text[..self.input.cursor]
                .char_indices()
                .next_back()
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.input.text.drain(prev..self.input.cursor);
            self.input.cursor = prev;
            self.input.cursor_blink_start = std::time::Instant::now();
        }
    }

    pub(crate) fn input_delete(&mut self) {
        if self.input.cursor < self.input.text.len() {
            let next = self.input.text[self.input.cursor..]
                .char_indices()
                .nth(1)
                .map(|(i, _)| self.input.cursor + i)
                .unwrap_or(self.input.text.len());
            self.input.text.drain(self.input.cursor..next);
            self.input.cursor_blink_start = std::time::Instant::now();
        }
    }

    pub(crate) fn input_move_left(&mut self) {
        if self.input.cursor > 0 {
            self.input.cursor = self.input.text[..self.input.cursor]
                .char_indices()
                .next_back()
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.input.cursor_blink_start = std::time::Instant::now();
        }
    }

    pub(crate) fn input_move_right(&mut self) {
        if self.input.cursor < self.input.text.len() {
            self.input.cursor = self.input.text[self.input.cursor..]
                .char_indices()
                .nth(1)
                .map(|(i, _)| self.input.cursor + i)
                .unwrap_or(self.input.text.len());
            self.input.cursor_blink_start = std::time::Instant::now();
        }
    }

    pub(crate) fn input_move_home(&mut self) {
        self.input.cursor = 0;
        self.input.cursor_blink_start = std::time::Instant::now();
    }

    pub(crate) fn input_move_end(&mut self) {
        self.input.cursor = self.input.text.len();
        self.input.cursor_blink_start = std::time::Instant::now();
    }

    // -----------------------------------------------------------------------
    // Dropup menu
    // -----------------------------------------------------------------------

    pub(crate) fn open_dropup(&mut self) {
        self.dropup.open = true;
        self.dropup.hovered_index = None;
        self.dropup.anim = Some(DropupAnimation {
            start: std::time::Instant::now(),
            from: 0.0,
            to: 1.0,
        });
    }

    pub(crate) fn close_dropup(&mut self) {
        self.dropup.open = false;
        self.dropup.hovered_index = None;
        self.dropup.anim = None;
    }

    /// Returns the scheme name for the selected index.
    pub(crate) fn dropup_scheme(&self, index: usize) -> Option<&'static str> {
        REGISTERED_SCHEMES.get(index).copied()
    }

    /// Current dropup animation progress (0.0 = closed, 1.0 = open).
    pub(crate) fn dropup_progress(&self) -> f32 {
        match &self.dropup.anim {
            Some(anim) => {
                let elapsed = anim.start.elapsed().as_secs_f32();
                let t = (elapsed / DROPUP_ANIM_DURATION).min(1.0);
                let ease = 1.0 - (1.0 - t).powi(3);
                anim.from + (anim.to - anim.from) * ease
            }
            None => {
                if self.dropup.open {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }

    /// Tick dropup animation. Returns `true` if a redraw is needed.
    pub(crate) fn tick_dropup(&mut self) -> bool {
        let anim = match &self.dropup.anim {
            Some(a) => a,
            None => return false,
        };
        let elapsed = anim.start.elapsed().as_secs_f32();
        if elapsed >= DROPUP_ANIM_DURATION {
            self.dropup.anim = None;
            false
        } else {
            true
        }
    }

    // -----------------------------------------------------------------------
    // Protocol switching
    // -----------------------------------------------------------------------

    /// Save current protocol text, prepare switch to a new scheme.
    /// Returns the new URI to navigate to.
    pub(crate) fn prepare_switch_protocol(&mut self, next_scheme: &str) -> String {
        let current_scheme = self.current_scheme().to_string();
        let current_path = self
            .uri
            .split_once("://")
            .map(|(_, p)| p)
            .unwrap_or("")
            .to_string();
        self.protocol_texts
            .insert(current_scheme, current_path);
        let new_path = self
            .protocol_texts
            .get(next_scheme)
            .cloned()
            .unwrap_or_default();
        format!("{}://{}", next_scheme, new_path)
    }

    // -----------------------------------------------------------------------
    // Bar height animation
    // -----------------------------------------------------------------------

    /// Start a bar height animation if the current height doesn't match the
    /// target for the active scheme.
    pub(crate) fn animate_bar_height_if_needed(&mut self) {
        let target = self.target_bar_height();
        if (self.status_bar_height - target).abs() > 0.5 {
            self.bar_height_anim = Some(BarHeightAnimation {
                start: std::time::Instant::now(),
                from: self.status_bar_height,
                to: target,
            });
        }
    }

    /// Tick bar height animation. Returns `true` if a redraw is needed.
    pub(crate) fn tick_bar_height(&mut self) -> bool {
        let anim = match &self.bar_height_anim {
            Some(a) => a,
            None => return false,
        };
        match anim.tick() {
            Some(h) => {
                self.status_bar_height = h;
                true
            }
            None => {
                let target = anim.to;
                self.bar_height_anim = None;
                self.status_bar_height = target;
                true
            }
        }
    }

    // -----------------------------------------------------------------------
    // Navigation state
    // -----------------------------------------------------------------------

    pub(crate) fn can_go_back(&self) -> bool {
        self.history.can_go_back()
    }

    pub(crate) fn can_go_forward(&self) -> bool {
        self.history.can_go_forward()
    }

    pub(crate) fn push_history(
        &mut self,
        document: &wallets_core::Document,
        scroll_offset: f32,
    ) {
        self.history.push(HistoryEntry {
            uri: self.uri.clone(),
            document: document.clone(),
            scroll_offset,
        });
    }

    pub(crate) fn go_back(
        &mut self,
        current_doc: &wallets_core::Document,
        scroll_offset: f32,
    ) -> Option<HistoryEntry> {
        let current = HistoryEntry {
            uri: self.uri.clone(),
            document: current_doc.clone(),
            scroll_offset,
        };
        self.history.go_back(current)
    }

    pub(crate) fn go_forward(
        &mut self,
        current_doc: &wallets_core::Document,
        scroll_offset: f32,
    ) -> Option<HistoryEntry> {
        let current = HistoryEntry {
            uri: self.uri.clone(),
            document: current_doc.clone(),
            scroll_offset,
        };
        self.history.go_forward(current)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use wallets_core::{Block, Document, Inline, ProtocolStatus};

    fn sample_doc() -> Document {
        Document {
            status: ProtocolStatus::ok("test"),
            title: "Test".to_string(),
            subtitle: None,
            byline: None,
            toc: Vec::new(),
            blocks: vec![Block::Paragraph(vec![Inline::Text(
                "Hello".to_string(),
            )])],
            references: Vec::new(),
        }
    }

    // -- Scheme queries --

    #[test]
    fn test_current_scheme_https() {
        let s = UserlandState::new("https://x".to_string());
        assert_eq!(s.current_scheme(), "https");
    }

    #[test]
    fn test_current_scheme_hello() {
        let s = UserlandState::new("hello://".to_string());
        assert_eq!(s.current_scheme(), "hello");
    }

    #[test]
    fn test_current_scheme_claude() {
        let s = UserlandState::new("claude://".to_string());
        assert_eq!(s.current_scheme(), "claude");
    }

    #[test]
    fn test_registered_schemes_includes_new() {
        assert_eq!(REGISTERED_SCHEMES.len(), 4);
        assert!(REGISTERED_SCHEMES.contains(&"claude"));
        assert!(REGISTERED_SCHEMES.contains(&"openai"));
    }

    #[test]
    fn test_multiline_schemes() {
        let claude = UserlandState::new("claude://".to_string());
        assert!(claude.is_multiline_scheme());
        let openai = UserlandState::new("openai://".to_string());
        assert!(openai.is_multiline_scheme());
        let hello = UserlandState::new("hello://".to_string());
        assert!(!hello.is_multiline_scheme());
        let https = UserlandState::new("https://x".to_string());
        assert!(!https.is_multiline_scheme());
    }

    // -- Status URL text --

    #[test]
    fn test_status_url_text_strips_scheme() {
        let s = UserlandState::new("https://example.com".to_string());
        assert_eq!(s.status_url_text(), "example.com");
    }

    #[test]
    fn test_status_url_text_strips_hello_scheme() {
        let s = UserlandState::new("hello://paul".to_string());
        assert_eq!(s.status_url_text(), "paul");
    }

    #[test]
    fn test_status_url_text_hello_empty() {
        let s = UserlandState::new("hello://".to_string());
        assert_eq!(s.status_url_text(), "");
    }

    #[test]
    fn test_status_url_text_loading_shows_ellipsis() {
        let mut s = UserlandState::new("https://example.com".to_string());
        s.is_loading = true;
        let text = s.status_url_text();
        assert!(text.contains("\u{2026}"));
        assert!(text.contains("example.com"));
    }

    #[test]
    fn test_status_url_text_not_loading_no_ellipsis() {
        let s = UserlandState::new("https://example.com".to_string());
        assert!(!s.status_url_text().contains("\u{2026}"));
    }

    // -- Status info text --

    #[test]
    fn test_status_info_text_format() {
        let s = UserlandState::new("hello://".to_string());
        let text = s.status_info_text("Light", 1.0, None);
        assert!(text.contains("Light"));
        assert!(text.contains("100%"));
    }

    #[test]
    fn test_status_info_text_loading() {
        let mut s = UserlandState::new("https://x".to_string());
        s.is_loading = true;
        let text = s.status_info_text("Light", 1.0, None);
        assert!(text.contains("Loading"));
    }

    #[test]
    fn test_status_info_includes_status_code() {
        let s = UserlandState::new("https://example.com".to_string());
        let text = s.status_info_text("Light", 1.0, Some("https-2000"));
        assert!(
            text.contains("https-2000"),
            "info text should include protocol status code, got: {text}"
        );
    }

    #[test]
    fn test_status_info_reflects_mode_change() {
        let s = UserlandState::new("hello://".to_string());
        let text = s.status_info_text("Dark", 1.0, None);
        assert!(text.contains("Dark"));
    }

    #[test]
    fn test_status_info_reflects_scale_change() {
        let s = UserlandState::new("hello://".to_string());
        let text = s.status_info_text("Light", 1.5, None);
        assert!(text.contains("150%"));
    }

    // -- Input focus --

    #[test]
    fn test_input_focus_changes_url_text() {
        let mut s = UserlandState::new("hello://paul".to_string());
        assert_eq!(s.status_url_text(), "paul");
        s.focus_input();
        assert_eq!(s.input.focus, InputFocus::Focused);
        assert_eq!(s.status_url_text(), "paul");
        s.input_insert_char('!');
        assert_eq!(s.status_url_text(), "paul!");
    }

    #[test]
    fn test_input_unfocus_cancel_restores() {
        let mut s = UserlandState::new("hello://paul".to_string());
        s.focus_input();
        s.input_insert_char('!');
        let nav = s.unfocus_input(false);
        assert!(nav.is_none());
        assert_eq!(s.status_url_text(), "paul");
    }

    #[test]
    fn test_input_unfocus_submit_navigates() {
        let mut s = UserlandState::new("hello://paul".to_string());
        s.focus_input();
        s.input.text = "world".to_string();
        let nav = s.unfocus_input(true);
        assert_eq!(nav, Some("hello://world".to_string()));
    }

    // -- Per-protocol text memory --

    #[test]
    fn test_protocol_texts_memory() {
        let mut s = UserlandState::new("hello://paul".to_string());
        // Switch to claude — saves "paul" for hello
        let uri = s.prepare_switch_protocol("claude");
        assert_eq!(uri, "claude://");
        // Switch back to hello — restores "paul"
        s.uri = "claude://".to_string();
        let uri = s.prepare_switch_protocol("hello");
        assert_eq!(uri, "hello://paul");
    }

    // -- Bar height animation --

    #[test]
    fn test_bar_height_animation_tick() {
        let anim = BarHeightAnimation {
            start: std::time::Instant::now(),
            from: STATUS_BAR_HEIGHT_SINGLE,
            to: STATUS_BAR_HEIGHT_MULTI,
        };
        assert!(anim.tick().is_some());
    }

    #[test]
    fn test_target_bar_height_multiline() {
        let s = UserlandState::new("claude://".to_string());
        assert_eq!(s.target_bar_height(), STATUS_BAR_HEIGHT_MULTI);
    }

    #[test]
    fn test_target_bar_height_single() {
        let s = UserlandState::new("hello://".to_string());
        assert_eq!(s.target_bar_height(), STATUS_BAR_HEIGHT_SINGLE);
    }

    // -- Navigation history --

    fn make_entry(uri: &str, scroll: f32) -> HistoryEntry {
        HistoryEntry {
            uri: uri.to_string(),
            document: sample_doc(),
            scroll_offset: scroll,
        }
    }

    #[test]
    fn test_history_empty_cannot_go_back() {
        let h = NavigationHistory::new();
        assert!(!h.can_go_back());
        assert!(!h.can_go_forward());
    }

    #[test]
    fn test_history_go_back_empty_returns_none() {
        let mut h = NavigationHistory::new();
        assert!(h.go_back(make_entry("current", 0.0)).is_none());
    }

    #[test]
    fn test_history_go_forward_empty_returns_none() {
        let mut h = NavigationHistory::new();
        assert!(h.go_forward(make_entry("current", 0.0)).is_none());
    }

    #[test]
    fn test_history_push_and_go_back() {
        let mut h = NavigationHistory::new();
        h.push(make_entry("page_a", 10.0));
        assert!(h.can_go_back());

        let restored = h.go_back(make_entry("page_b", 20.0)).unwrap();
        assert_eq!(restored.uri, "page_a");
        assert_eq!(restored.scroll_offset, 10.0);
        assert!(!h.can_go_back());
        assert!(h.can_go_forward());
    }

    #[test]
    fn test_history_back_then_forward() {
        let mut h = NavigationHistory::new();
        h.push(make_entry("page_a", 10.0));

        let restored_a = h.go_back(make_entry("page_b", 20.0)).unwrap();
        assert_eq!(restored_a.uri, "page_a");

        let restored_b = h.go_forward(restored_a).unwrap();
        assert_eq!(restored_b.uri, "page_b");
        assert_eq!(restored_b.scroll_offset, 20.0);
    }

    #[test]
    fn test_history_mid_stack_truncation() {
        let mut h = NavigationHistory::new();
        h.push(make_entry("page_a", 0.0));
        h.push(make_entry("page_b", 0.0));

        let _ = h.go_back(make_entry("page_c", 0.0));
        assert!(h.can_go_forward());

        h.push(make_entry("page_d", 0.0));
        assert!(!h.can_go_forward());
        assert!(h.can_go_back());
    }

    #[test]
    fn test_history_scroll_offset_preserved() {
        let mut h = NavigationHistory::new();
        h.push(make_entry("page_a", 42.5));

        let restored = h.go_back(make_entry("page_b", 100.0)).unwrap();
        assert_eq!(restored.scroll_offset, 42.5);

        let back_to_b = h.go_forward(restored).unwrap();
        assert_eq!(back_to_b.scroll_offset, 100.0);
    }

    #[test]
    fn test_history_cap_at_100() {
        let mut h = NavigationHistory::new();
        for i in 0..110 {
            h.push(make_entry(&format!("page_{i}"), i as f32));
        }
        assert_eq!(h.back.len(), HISTORY_MAX);
        assert_eq!(h.back[0].uri, "page_10");
    }

    // -- Source base --

    #[test]
    fn test_source_base_https() {
        let s = UserlandState::new("https://en.wikipedia.org/wiki/Rust".to_string());
        assert_eq!(s.source_base(), "https://en.wikipedia.org");
    }

    #[test]
    fn test_source_base_hello() {
        let s = UserlandState::new("hello://paul".to_string());
        assert_eq!(s.source_base(), "hello://paul");
    }
}
