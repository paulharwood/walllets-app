use wallets_core::{Protocol, ViewToolkit};

/// The simplest possible protocol. Pushes static text to the View.
pub(crate) struct HelloProtocol;

impl Protocol for HelloProtocol {
    fn build(&self, toolkit: &mut dyn ViewToolkit) {
        toolkit.display_text("hello", "Hello World");
    }
}
