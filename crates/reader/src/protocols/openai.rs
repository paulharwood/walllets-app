use wallets_core::{Protocol, ViewToolkit};

/// OpenAI protocol. Produces a placeholder document for the `openai://` scheme.
pub(crate) struct OpenaiProtocol {
    path: String,
}

impl OpenaiProtocol {
    pub(crate) fn new(uri: &str) -> Self {
        let path = uri.split("://").nth(1).unwrap_or("").to_string();
        Self { path }
    }
}

impl Protocol for OpenaiProtocol {
    fn build(&self, toolkit: &mut dyn ViewToolkit) {
        let _ = &self.path;
        toolkit.display_text("openai", "OpenAI");
    }
}
