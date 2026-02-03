use wallets_core::{Protocol, ViewToolkit};

/// The simplest possible protocol. Greets the user by name from the URI path.
///
/// - `hello://` → "Hello World!"
/// - `hello://paul` → "Hello Paul!"
pub(crate) struct HelloProtocol {
    name: String,
}

impl HelloProtocol {
    /// Create a HelloProtocol from a URI. Extracts the path after `hello://`,
    /// capitalises the first letter, and defaults to "World" if empty.
    pub(crate) fn new(uri: &str) -> Self {
        let path = uri.split("://").nth(1).unwrap_or("").trim_matches('/');
        let name = if path.is_empty() {
            "World".to_string()
        } else {
            let mut chars = path.chars();
            match chars.next() {
                Some(first) => {
                    let upper: String = first.to_uppercase().collect();
                    format!("{}{}", upper, chars.as_str())
                }
                None => "World".to_string(),
            }
        };
        Self { name }
    }
}

impl Protocol for HelloProtocol {
    fn build(&self, toolkit: &mut dyn ViewToolkit) {
        toolkit.display_text("hello", &format!("Hello {}!", self.name));
    }
}
