//! Export the editable brand mark as a monochrome SVG and native vector PDF.

use std::path::Path;
use std::process::Command;

use qiyan_core::product::{INPUT_SOURCE_ICON_FILE, INPUT_SOURCE_ICON_SIZE};

const BRAND_COLOR: &str = "#24665A";

pub fn monochrome_svg(brand: &str) -> Result<String, String> {
    let fill = format!("fill=\"{BRAND_COLOR}\"");
    if brand.matches(&fill).count() != 1 {
        return Err("brand SVG must have exactly one shared brand-color fill".to_owned());
    }
    Ok(brand.replace(&fill, "fill=\"#000000\""))
}

pub fn export() -> Result<(), String> {
    let root = crate::bundle::repo_root();
    let design = root.join("designs/qiyan-brand");
    let resources = root.join("platforms/macos/resources");
    let brand =
        std::fs::read_to_string(design.join("qiyan.svg")).map_err(|error| error.to_string())?;
    let monochrome = monochrome_svg(&brand)?;
    let svg = design.join("qiyan-template.svg");
    std::fs::write(&svg, monochrome).map_err(|error| error.to_string())?;
    let pdf = resources.join(INPUT_SOURCE_ICON_FILE);
    export_pdf(&svg, &pdf)?;
    std::fs::copy(&pdf, design.join("qiyan.pdf")).map_err(|error| error.to_string())?;
    println!(
        "icons: {} ({INPUT_SOURCE_ICON_SIZE} × {INPUT_SOURCE_ICON_SIZE} pt vector PDF)",
        pdf.display()
    );
    Ok(())
}

fn export_pdf(svg: &Path, pdf: &Path) -> Result<(), String> {
    let temporary = pdf.with_extension("pdf.partial");
    let size = INPUT_SOURCE_ICON_SIZE.to_string();
    let output = Command::new("rsvg-convert")
        .args([
            "--format", "pdf1.4", "--dpi-x", "72", "--dpi-y", "72", "--width", &size, "--height",
            &size,
        ])
        .arg(svg)
        .arg("--output")
        .arg(&temporary)
        .output()
        .map_err(|error| format!("rsvg-convert: {error}; install librsvg to regenerate icons"))?;
    crate::bundle::check_output("rsvg-convert", &output)?;
    std::fs::rename(temporary, pdf).map_err(|error| error.to_string())
}

/// Read actual AppKit image representations; do not resize or retint them to
/// conceal a malformed bundle. No TIS registration or app activation occurs.
pub fn check_bundle(app: &Path) -> Result<(), String> {
    let report = qiyan_macos::icons::inspect(app)?;
    println!(
        "{}",
        serde_json::to_string(&report).map_err(|error| error.to_string())?
    );
    report.ensure_valid()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRAND: &str = include_str!("../../designs/qiyan-brand/qiyan.svg");

    fn render(svg: &str, size: u32) -> resvg::tiny_skia::Pixmap {
        let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).unwrap();
        assert_eq!(tree.size().width(), 64.0);
        assert_eq!(tree.size().height(), 64.0);
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(size as f32 / 64.0, size as f32 / 64.0),
            &mut pixmap.as_mut(),
        );
        pixmap
    }

    #[test]
    fn monochrome_changes_only_the_shared_fill() {
        let mono = monochrome_svg(BRAND).unwrap();
        assert_eq!(mono.replace("#000000", BRAND_COLOR), BRAND);
        assert_eq!(
            mono,
            include_str!("../../designs/qiyan-brand/qiyan-template.svg")
        );
    }

    #[test]
    fn preview_uses_the_canonical_svg_paths() {
        let preview = include_str!("../../designs/qiyan-brand/preview.html");
        for path in BRAND.split("<path ").skip(1) {
            let geometry = path
                .split_once("d=\"")
                .unwrap()
                .1
                .split('"')
                .next()
                .unwrap();
            assert!(preview.contains(&format!("d=\"{geometry}\"")));
        }
    }

    #[test]
    fn the_mark_has_no_font_bitmap_or_external_asset_dependency() {
        for element in [
            "<text",
            "<image",
            "<script",
            "<foreignObject",
            "href=",
            "url(",
        ] {
            assert!(!BRAND.contains(element), "SVG contains {element}");
        }
    }

    #[test]
    fn invalid_or_ambiguous_brand_colors_are_rejected() {
        assert!(monochrome_svg("<svg></svg>").is_err());
        assert!(monochrome_svg("<g fill=\"#24665A\"><path fill=\"#24665A\"/></g>").is_err());
    }

    #[test]
    fn small_marks_render_without_clipping_or_losing_their_silhouette() {
        let mono = monochrome_svg(BRAND).unwrap();
        for size in [16, 18, 24, 32, 48, 64] {
            let brand = render(BRAND, size);
            let mark = render(&mono, size);
            let filled = mark
                .pixels()
                .iter()
                .filter(|pixel| pixel.alpha() > 128)
                .count();
            assert!(
                filled > (size * size / 4) as usize,
                "empty or too thin at {size}px"
            );
            assert!(
                filled < (size * size * 3 / 5) as usize,
                "counter lost at {size}px"
            );
            for (index, (color, black)) in brand.pixels().iter().zip(mark.pixels()).enumerate() {
                assert_eq!(
                    color.alpha(),
                    black.alpha(),
                    "different geometry at {size}px"
                );
                assert_eq!((black.red(), black.green(), black.blue()), (0, 0, 0));
                let x = index as u32 % size;
                let y = index as u32 / size;
                if x == 0 || y == 0 || x == size - 1 || y == size - 1 {
                    assert_eq!(black.alpha(), 0, "clipped at {size}px");
                }
            }
        }
    }

    #[test]
    fn native_pdf_is_vector_only_and_matches_the_preview_asset() {
        let native = include_bytes!("../../platforms/macos/resources/QiyanInputSourceTemplate.pdf");
        assert!(native.starts_with(b"%PDF-"));
        let contents = String::from_utf8_lossy(native);
        assert!(contents.contains("/MediaBox [ 0 0 16 16 ]"));
        assert!(!contents.contains("/Subtype /Image"));
        assert_eq!(
            native,
            include_bytes!("../../designs/qiyan-brand/qiyan.pdf")
        );
    }
}
