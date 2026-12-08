//! Prints what the handlers extract from files: `cargo run --example inspect -- <files…>`

use std::path::Path;

use kramuri::handlers::{PreviewData, handler_for};
use kramuri::registry::registry;

fn main() {
    for arg in std::env::args().skip(1) {
        let path = Path::new(&arg);
        let t = registry().detect(path, None);
        println!("== {arg} ({} / {})", t.id, t.category);
        let Some(h) = handler_for(&t.id) else {
            println!("   no handler");
            continue;
        };
        let out = h.process(path);
        println!("   metadata: {}", out.metadata);
        println!(
            "   search_text: {:?}",
            out.search_text.chars().take(300).collect::<String>()
        );
        match out.preview {
            PreviewData::Image(b) => match image::load_from_memory(&b) {
                Ok(img) => {
                    println!(
                        "   preview: {}x{} ({} bytes)",
                        img.width(),
                        img.height(),
                        b.len()
                    );
                    // KRAMURI_INSPECT_OUT=<dir> saves the previews for a visual check.
                    if let Ok(dir) = std::env::var("KRAMURI_INSPECT_OUT") {
                        let name = path.file_name().unwrap().to_string_lossy();
                        // As stored: technical thumbnails cropped to their content.
                        let img = if matches!(t.id.as_str(), "png" | "jpeg" | "webp") {
                            img.to_rgba8()
                        } else {
                            kramuri::preview::trim::trim(img.to_rgba8())
                        };
                        let _ = img.save(Path::new(&dir).join(format!("{name}.png")));
                    }
                }
                Err(e) => println!("   preview: undecodable ({e})"),
            },
            PreviewData::None(r) => println!("   preview: none ({r})"),
            PreviewData::Error(e) => println!("   preview: ERROR {e}"),
        }
    }
}
