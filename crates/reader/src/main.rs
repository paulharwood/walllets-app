mod protocols;
mod view;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let uri = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "hello://".to_string());

    eprintln!("Resolving {uri}...");
    let protocol = protocols::resolve(&uri).await?;

    let mut content = view::ViewContent::new();
    protocol.build(&mut content);

    let app = view::App::new(content, uri);
    app.run()
}
