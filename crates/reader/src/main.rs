mod icons;
mod protocols;
mod userland;
mod view;

use wallets_core::*;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let uri = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "hello://".to_string());

    let text_only = std::env::args().any(|a| a == "--text");

    eprintln!("Resolving {uri}...");
    let protocol = protocols::resolve(&uri).await?;

    let mut content = view::ViewContent::new();
    protocol.build(&mut content);

    if text_only {
        if let Some(doc) = &content.document {
            print_document(doc);
        } else {
            println!("NO DOCUMENT — protocol did not set a document");
        }
        return Ok(());
    }

    let app = view::App::new(content, uri);
    app.run()
}

fn print_document(doc: &Document) {
    println!("STATUS: {}", doc.status);
    println!("TITLE: {}", doc.title);
    if let Some(sub) = &doc.subtitle {
        println!("SUBTITLE: {sub}");
    }
    if let Some(byline) = &doc.byline {
        if !byline.authors.is_empty() {
            println!("AUTHORS: {}", byline.authors.join(", "));
        }
        if let Some(src) = &byline.source {
            println!("SOURCE: {src}");
        }
    }
    println!("TOC: {} entries", doc.toc.len());
    for entry in &doc.toc {
        println!("  {}{}", "  ".repeat(entry.level as usize - 1), entry.text);
    }
    println!("BLOCKS: {}", doc.blocks.len());
    for (i, block) in doc.blocks.iter().enumerate() {
        print_block(block, i, 0);
    }
    println!("REFERENCES: {}", doc.references.len());
}

fn print_block(block: &Block, index: usize, indent: usize) {
    let pad = "  ".repeat(indent);
    match block {
        Block::Heading { level, text, anchor } => {
            println!("{pad}[{index}] H{level} (#{anchor}): {}", inline_text(text));
        }
        Block::Paragraph(inlines) => {
            let text = inline_text(inlines);
            let preview = if text.len() > 120 { &text[..120] } else { &text };
            println!("{pad}[{index}] P: {preview}");
        }
        Block::Image { src, alt } => {
            println!("{pad}[{index}] IMG: {alt} — {src}");
        }
        Block::Figure { src, alt, caption } => {
            println!("{pad}[{index}] FIG: {alt} — {src}");
            println!("{pad}       caption: {}", inline_text(caption));
        }
        Block::UnorderedList(items) => {
            println!("{pad}[{index}] UL ({} items)", items.len());
            for (j, item) in items.iter().enumerate() {
                for b in &item.content {
                    print_block(b, j, indent + 1);
                }
            }
        }
        Block::OrderedList { items, start } => {
            println!("{pad}[{index}] OL ({} items, start={start})", items.len());
            for (j, item) in items.iter().enumerate() {
                for b in &item.content {
                    print_block(b, j, indent + 1);
                }
            }
        }
        Block::CodeBlock { language, code } => {
            let lang = language.as_deref().unwrap_or("plain");
            let preview = if code.len() > 80 { &code[..80] } else { code };
            println!("{pad}[{index}] CODE ({lang}): {preview}");
        }
        Block::BlockQuote(blocks) => {
            println!("{pad}[{index}] BLOCKQUOTE ({} blocks)", blocks.len());
            for (j, b) in blocks.iter().enumerate() {
                print_block(b, j, indent + 1);
            }
        }
        Block::Table { caption, headers, rows } => {
            let cap = caption.as_ref().map(|c| inline_text(c)).unwrap_or_default();
            println!("{pad}[{index}] TABLE: {cap} ({} cols, {} rows)", headers.len(), rows.len());
        }
        Block::ThematicBreak => {
            println!("{pad}[{index}] ---");
        }
    }
}

fn inline_text(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            Inline::Text(t) => out.push_str(t),
            Inline::Strong(c) | Inline::Emphasis(c) | Inline::Superscript(c) | Inline::Subscript(c) => {
                out.push_str(&inline_text(c));
            }
            Inline::Link { content, .. } => out.push_str(&inline_text(content)),
            Inline::Code(t) => out.push_str(t),
        }
    }
    out
}
