//! Read-only AppKit checks for native input-source image resources.

use std::path::Path;

use objc2::rc::autoreleasepool;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSBundleImageExtension, NSImage, NSMenu, NSMenuItem};
use objc2_foundation::{NSBundle, NSString};
use qiyan_core::product::{DISPLAY_NAME, INPUT_SOURCE_ICON_FILE, INPUT_SOURCE_ICON_SIZE};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ImageReport {
    pub width: f64,
    pub height: f64,
    pub is_template: bool,
    pub representation_count: usize,
    /// Total height of a one-item native menu, including AppKit's menu padding.
    pub menu_height: f64,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct IconReport {
    pub resource: String,
    pub named: ImageReport,
    pub explicit: ImageReport,
}

impl IconReport {
    pub fn ensure_valid(&self) -> Result<(), String> {
        let expected = f64::from(INPUT_SOURCE_ICON_SIZE);
        for (lookup, image) in [("basename", &self.named), ("filename", &self.explicit)] {
            if image.width != expected || image.height != expected {
                return Err(format!(
                    "native icon {lookup} lookup returned {} × {} pt, expected {expected} × {expected} pt",
                    image.width, image.height,
                ));
            }
            if image.representation_count != 1 {
                return Err(format!(
                    "native icon {lookup} lookup merged {} representations; expected only the dedicated PDF",
                    image.representation_count,
                ));
            }
        }
        if !self.named.is_template {
            return Err("native icon basename lookup did not produce a template image".to_owned());
        }
        Ok(())
    }
}

/// Uses AppKit's real resource lookup without resizing the image, registering an
/// input source, activating NSApplication, or displaying the measured menu.
pub fn inspect(app: &Path) -> Result<IconReport, String> {
    let mtm = MainThreadMarker::new().ok_or("native icon inspection requires the main thread")?;
    let app = std::fs::canonicalize(app).map_err(|error| format!("{}: {error}", app.display()))?;
    autoreleasepool(|_| {
        let bundle = NSBundle::bundleWithPath(&NSString::from_str(&app.to_string_lossy()))
            .ok_or_else(|| format!("cannot open image bundle: {}", app.display()))?;
        let stem = Path::new(INPUT_SOURCE_ICON_FILE)
            .file_stem()
            .expect("native icon has a basename")
            .to_string_lossy();
        let load = |name: &str| -> Result<ImageReport, String> {
            let image = bundle
                .imageForResource(&NSString::from_str(name))
                .ok_or_else(|| format!("native image resource is missing: {name}"))?;
            Ok(image_report(&image, mtm))
        };
        Ok(IconReport {
            resource: INPUT_SOURCE_ICON_FILE.to_owned(),
            named: load(&stem)?,
            explicit: load(INPUT_SOURCE_ICON_FILE)?,
        })
    })
}

fn image_report(image: &NSImage, mtm: MainThreadMarker) -> ImageReport {
    let size = image.size();
    let menu = NSMenu::new(mtm);
    let item = NSMenuItem::new(mtm);
    item.setTitle(&NSString::from_str(DISPLAY_NAME));
    item.setImage(Some(image));
    menu.addItem(&item);
    ImageReport {
        width: size.width,
        height: size.height,
        is_template: image.isTemplate(),
        representation_count: image.representations().count(),
        menu_height: menu.size().height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> IconReport {
        let image = ImageReport {
            width: 16.0,
            height: 16.0,
            is_template: true,
            representation_count: 1,
            menu_height: 32.0,
        };
        IconReport {
            resource: INPUT_SOURCE_ICON_FILE.to_owned(),
            named: image.clone(),
            explicit: image,
        }
    }

    #[test]
    fn a_single_native_template_image_passes() {
        report().ensure_valid().unwrap();
    }

    #[test]
    fn an_oversized_basename_or_filename_lookup_fails() {
        let mut oversized = report();
        oversized.named.width = 64.0;
        assert!(oversized.ensure_valid().is_err());
        let mut oversized = report();
        oversized.explicit.height = 64.0;
        assert!(oversized.ensure_valid().is_err());
    }

    #[test]
    fn merged_or_non_template_images_fail() {
        let mut merged = report();
        merged.named.representation_count = 2;
        assert!(merged.ensure_valid().is_err());
        let mut plain = report();
        plain.named.is_template = false;
        assert!(plain.ensure_valid().is_err());
    }
}
