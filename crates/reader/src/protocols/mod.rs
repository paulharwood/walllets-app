pub(crate) mod hello;
pub(crate) mod web;

use wallets_core::Protocol;

/// Resolve a URI to the appropriate protocol handler.
/// Dispatches by scheme: `hello://`, `https://`, etc.
pub(crate) async fn resolve(uri: &str) -> anyhow::Result<Box<dyn Protocol>> {
    let scheme = uri.split("://").next().unwrap_or("");

    match scheme {
        "hello" => Ok(Box::new(hello::HelloProtocol)),
        "https" | "http" => {
            let protocol = web::WebProtocol::fetch(uri).await?;
            Ok(Box::new(protocol))
        }
        _ => anyhow::bail!("unsupported protocol scheme: {scheme}://"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wallets_core::{Document, ViewToolkit};

    /// Minimal ViewToolkit that captures the document for assertion.
    struct CaptureToolkit {
        doc: Option<Document>,
    }

    impl CaptureToolkit {
        fn new() -> Self {
            Self { doc: None }
        }
    }

    impl ViewToolkit for CaptureToolkit {
        fn set_document(&mut self, doc: Document) {
            self.doc = Some(doc);
        }
    }

    #[tokio::test]
    async fn test_resolve_hello_scheme() {
        let result = resolve("hello://world").await;
        assert!(result.is_ok(), "hello:// scheme should resolve without error");

        // Verify the protocol produces output when built
        let protocol = result.unwrap();
        let mut toolkit = CaptureToolkit::new();
        protocol.build(&mut toolkit);

        assert!(
            toolkit.doc.is_some(),
            "HelloProtocol should set a document via display_text"
        );
    }

    #[tokio::test]
    async fn test_resolve_unsupported_scheme() {
        let result = resolve("ftp://example.com").await;
        assert!(result.is_err(), "ftp:// should return an error");

        let err_msg = match result {
            Err(e) => e.to_string(),
            Ok(_) => panic!("expected error for ftp:// scheme"),
        };
        assert!(
            err_msg.contains("unsupported protocol scheme"),
            "error should mention unsupported scheme, got: {err_msg}"
        );
        assert!(
            err_msg.contains("ftp"),
            "error should mention ftp, got: {err_msg}"
        );
    }
}
