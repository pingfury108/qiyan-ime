//! The native container and the NSH candidate outline use one point radius.

use nsh_platform_macos::AppOptions;
use objc2::rc::autoreleasepool;
use objc2::runtime::{Bool, NSObjectProtocol};
use objc2::{define_class, msg_send, AllocAnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSGraphicsContext,
    NSPanel, NSView, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::CALayer;

define_class!(
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "QiyanCandidateWindow"]
    pub struct QiyanCandidateWindow;
    unsafe impl NSObjectProtocol for QiyanCandidateWindow {}
    impl QiyanCandidateWindow {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> Bool { Bool::NO }
        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> Bool { Bool::NO }
    }
);

pub fn window(mtm: MainThreadMarker, frame: NSRect) -> objc2::rc::Retained<NSPanel> {
    // SAFETY: designated NSPanel initializer; the subclass adds no ivars.
    let panel: objc2::rc::Retained<QiyanCandidateWindow> = unsafe {
        msg_send![
            QiyanCandidateWindow::alloc(mtm), initWithContentRect: frame,
            styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            backing: NSBackingStoreType::Buffered, defer: false
        ]
    };
    panel.into_super()
}

pub fn options() -> AppOptions {
    AppOptions {
        transparent: true,
        ..AppOptions::default()
    }
}

pub fn apply(view: &NSView) -> Result<(), String> {
    view.setWantsLayer(true);
    let layer = view
        .layer()
        .ok_or("candidate container has no backing layer")?;
    layer.setCornerRadius(f64::from(qiyan_ui::PANEL_CORNER_RADIUS));
    layer.setMasksToBounds(true);
    Ok(())
}

#[derive(serde::Serialize)]
pub struct AppearanceReport {
    pub radius: f64,
    pub masks_to_bounds: bool,
    pub transparent: bool,
    pub corner_alpha: [f64; 4],
    pub center_alpha: f64,
    pub can_become_key: bool,
    pub can_become_main: bool,
    pub default_panel_can_become_key: bool,
}

/// Rasterize only our own offscreen layers. This reads no screen/window content
/// and needs neither screen-recording access nor a running input session.
pub fn inspect() -> Result<AppearanceReport, String> {
    let mtm = MainThreadMarker::new()
        .ok_or("candidate appearance inspection requires the main thread")?;
    autoreleasepool(|_| {
        let frame = NSRect::new(NSPoint::default(), NSSize::new(120.0, 34.0));
        let panel = window(mtm, frame);
        let baseline = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            frame,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        let view = NSView::initWithFrame(NSView::alloc(mtm), frame);
        apply(&view)?;
        let layer = view.layer().expect("configured layer");
        layer.setBounds(frame);
        layer.setHidden(false);
        let child = CALayer::new();
        child.setFrame(frame);
        child.setBackgroundColor(Some(&NSColor::whiteColor().CGColor()));
        layer.addSublayer(&child);
        // SAFETY: AppKit owns a 120 × 34 interleaved RGBA bitmap, with no
        // external planes. Its memory is valid until bitmap drops.
        let bitmap = unsafe { NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), 120, 34, 8, 4, true, false,
            NSDeviceRGBColorSpace, 120 * 4, 32,
        ) }.ok_or("cannot allocate candidate appearance bitmap")?;
        let data = bitmap.bitmapData();
        if data.is_null() {
            return Err("candidate appearance bitmap has no data".to_owned());
        }
        unsafe {
            std::slice::from_raw_parts_mut(data, bitmap.bytesPerRow() as usize * 34).fill(0);
        }
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)
            .ok_or("cannot create candidate appearance graphics context")?;
        let cg = context.CGContext();
        layer.renderInContext(&cg);
        let alpha = |x, y| {
            bitmap
                .colorAtX_y(x, y)
                .map(|color| color.alphaComponent())
                .ok_or("cannot sample candidate bitmap")
        };
        Ok(AppearanceReport {
            radius: layer.cornerRadius(),
            masks_to_bounds: layer.masksToBounds(),
            transparent: options().transparent,
            corner_alpha: [alpha(0, 0)?, alpha(119, 0)?, alpha(0, 33)?, alpha(119, 33)?],
            center_alpha: alpha(60, 17)?,
            can_become_key: panel.canBecomeKeyWindow(),
            can_become_main: panel.canBecomeMainWindow(),
            default_panel_can_become_key: baseline.canBecomeKeyWindow(),
        })
    })
}
