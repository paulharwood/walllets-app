use wallets_core::{Protocol, ViewToolkit};

/// Claude AI protocol. Produces a placeholder document for the `claude://` scheme.
pub(crate) struct ClaudeProtocol {
    path: String,
}

impl ClaudeProtocol {
    pub(crate) fn new(uri: &str) -> Self {
        let path = uri.split("://").nth(1).unwrap_or("").to_string();
        Self { path }
    }
}

impl Protocol for ClaudeProtocol {
    fn build(&self, toolkit: &mut dyn ViewToolkit) {
        let _ = &self.path;
        toolkit.display_text("claude", "Claude");
    }
}
