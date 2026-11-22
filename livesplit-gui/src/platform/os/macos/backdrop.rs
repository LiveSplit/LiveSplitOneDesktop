//! The system menu material behind a popup's retained content.
//!
//! This module owns one AppKit backdrop view, inserted beneath winit's view in
//! the window's plain content container. It does not own the window, the
//! presenter's layer or any popup content, and it never paints rows: the popup
//! still draws its items with Skia on a transparent surface above the material.
//! AppKit releases the backdrop together with the window's view hierarchy.
//! It also rounds the content container's layer, so the window's composited
//! shape, and the shadow derived from it, match the material's corners.
//!
//! Callers install it once per popup window on the UI thread, before the
//! software presenter attaches its layer to winit's view, after giving the
//! window the application's theme: the material follows its window's
//! effective appearance, so otherwise light glass could sit beneath rows
//! painted for the dark theme, or vice versa.
//!
//! Why a sibling view rather than the presenter's own layer: the presenter
//! replaces its layer contents every frame and must stay unaware of materials.
//! Native menus get their frosting from the window server compositing the
//! desktop behind the window, which only an AppKit effect view can request.
//!
//! Why beside the glass rather than in `NSGlassEffectView.contentView`: Apple
//! places a glass view's content there so AppKit can adapt it to what the
//! glass shows (vibrancy, an appearance flipped to stay legible). The popup's
//! content is one opaque-to-AppKit bitmap already painted for the
//! application's theme, which those treatments cannot adapt and must not
//! recolor. Reparenting winit's view into a view AppKit manages would also
//! put winit's own view, responder and layer assumptions at risk for no
//! visible gain.

use block2::RcBlock;
use objc2::{
    MainThreadMarker, MainThreadOnly, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool},
};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBezierPath, NSColor, NSGlassEffectView, NSGlassEffectViewStyle,
    NSImage, NSImageResizingMode, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindowOrderingMode,
};
use objc2_foundation::{NSEdgeInsets, NSRect, NSSize, ns_string};

/// Insert the menu material below `view`, rounded to the popup's panel radius.
pub(crate) fn install(view: &NSView, radius: f32) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("AppKit popup material requires the main thread")?;
    // SAFETY: The superview is an unretained back-reference. The borrowed view
    // is live and attached on this UI thread, so its container (the window's
    // content view) is alive too; the call returns a new strong reference.
    let container =
        unsafe { view.superview() }.ok_or("winit's popup view has no content container")?;
    let window = view
        .window()
        .ok_or("the popup view is not attached to a window")?;

    let frame = container.bounds();
    let radius = f64::from(radius);
    // `NSGlassEffectView` (Liquid Glass) is what macOS 26 and later use for
    // their own menus. Looking the class up at runtime keeps the deployment
    // target at macOS 13, where the classic menu material is the native look.
    let backdrop = if AnyClass::get(c"NSGlassEffectView").is_some() {
        glass(mtm, frame, radius)
    } else {
        menu_material(mtm, frame, radius)
    };

    // Menus and suggestion lists resize while open, for example while filtering.
    backdrop.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    container.addSubview_positioned_relativeTo(&backdrop, NSWindowOrderingMode::Below, Some(view));
    round_container(&container, radius)?;

    // The window server derives a transparent window's shadow from its
    // content. Recompute it now that the rounded material defines that shape.
    window.invalidateShadow();
    Ok(())
}

/// Round the whole content container, not only the material.
///
/// The material alone is rounded, but winit's view and the presenter's layer
/// above it still span the window's full rectangle. The window server then
/// treats the square corners as content: the window shadow keeps square
/// corners that show as dark wedges outside the rounded glass. Masking the
/// container gives every layer, and therefore the shadow, the panel's shape.
fn round_container(container: &NSView, radius: f64) -> Result<(), String> {
    container.setWantsLayer(true);
    // SAFETY: `layer` is a property of NSView returning its CALayer, which
    // exists after `setWantsLayer(true)`. The returned object is retained.
    let layer: Option<Retained<AnyObject>> = unsafe { msg_send![container, layer] };
    let layer = layer.ok_or("the popup content container has no layer")?;
    // SAFETY: These are CALayer properties with the given argument types
    // (CGFloat, BOOL and NSString), set on the main thread that owns the view.
    // The continuous curve matches the corners AppKit draws for its glass.
    unsafe {
        let () = msg_send![&layer, setCornerRadius: radius];
        let () = msg_send![&layer, setCornerCurve: ns_string!("continuous")];
        let () = msg_send![&layer, setMasksToBounds: true];
    }
    Ok(())
}

fn glass(mtm: MainThreadMarker, frame: NSRect, radius: f64) -> Retained<NSView> {
    let glass = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(mtm), frame);
    glass.setStyle(NSGlassEffectViewStyle::Regular);
    glass.setCornerRadius(radius);
    glass.into_super()
}

fn menu_material(mtm: MainThreadMarker, frame: NSRect, radius: f64) -> Retained<NSView> {
    let material = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame);
    material.setMaterial(NSVisualEffectMaterial::Menu);
    material.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    // Popups are non-activating panels. Without an explicit state the material
    // would render inactive (flat gray) while the owner window keeps key focus.
    material.setState(NSVisualEffectState::Active);
    material.setMaskImage(Some(&rounded_mask(radius)));
    material.into_super()
}

/// A stretchable rounded-rectangle mask: AppKit's documented way to round an
/// effect view, since its layer is managed by AppKit and must not be masked.
/// The corners are cap insets, so resizing keeps their radius exact.
fn rounded_mask(radius: f64) -> Retained<NSImage> {
    // One stretchable point between the two corner caps on each axis.
    let edge = radius * 2.0 + 1.0;
    let draw = RcBlock::new(move |rect: NSRect| -> Bool {
        NSColor::blackColor().setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).fill();
        Bool::YES
    });
    let mask = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(edge, edge), false, &draw);
    mask.setCapInsets(NSEdgeInsets {
        top: radius,
        left: radius,
        bottom: radius,
        right: radius,
    });
    mask.setResizingMode(NSImageResizingMode::Stretch);
    mask
}
