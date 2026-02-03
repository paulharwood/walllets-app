pub(crate) mod hello;
pub(crate) mod web;

use wallets_core::Protocol;

/// Resolve a URI to the appropriate protocol handler.
/// Dispatches by scheme: `hello://`, `https://`, etc.
pub(crate) async fn resolve(uri: &str) -> anyhow::Result<Box<dyn Protocol>> {
    let scheme = uri.split("://").next().unwrap_or("");

    match scheme {
        "hello" => Ok(Box::new(hello::HelloProtocol::new(uri))),
        "https" | "http" => {
            let protocol = web::WebProtocol::fetch(uri).await;
            Ok(Box::new(protocol))
        }
        _ => anyhow::bail!("unsupported protocol scheme: {scheme}://"),
    }
}
