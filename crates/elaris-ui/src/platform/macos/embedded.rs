//! A transparent drawable for a subtree of the owning AppKit window.

#![allow(unsafe_code)]

use std::{collections::{HashMap, HashSet}, sync::{Arc, Mutex}};
#[cfg(feature = "native-swiftui")]
use std::ffi::{CString, c_void};

use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2_app_kit::NSBezelStyle;
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};

use crate::render::{Gpu, Renderer};
use crate::runtime::{RuntimeCore, Waker};

#[derive(Clone, Debug)]
pub(crate) enum NativeEvent { Press(String, u64), Value(String, u64, crate::NativeValue) }

fn queue_native_event(queue: &Arc<Mutex<Vec<NativeEvent>>>, event: NativeEvent) {
    let mut queue = queue.lock().unwrap_or_else(|p| p.into_inner());
    if let NativeEvent::Value(key, node, value) = event {
        if let Some(NativeEvent::Value(_, _, previous)) = queue.iter_mut().find(|e| matches!(e, NativeEvent::Value(k, n, _) if k == &key && *n == node)) { *previous = value; }
        else { queue.push(NativeEvent::Value(key, node, value)); }
    } else { queue.push(event); }
}

fn retain_live_native_events(events: &mut Vec<NativeEvent>, mut active_host: impl FnMut(&str) -> Option<u64>) {
    events.retain(|event| match event {
        NativeEvent::Press(key, host_id) | NativeEvent::Value(key, host_id, _) => active_host(key) == Some(*host_id),
    });
}

#[derive(Default)]
pub(crate) struct Hosts {
    by_key: HashMap<&'static str, Embedded>,
    glass_groups: HashMap<String, GlassGroupHost>,
    native_by_key: HashMap<String, NativeButtonHost>,
    native_actions: Arc<Mutex<Vec<NativeEvent>>>,
    next_native_host_id: u64,
}

struct GlassGroupHost {
    view: Retained<AnyObject>,
    content: Retained<AnyObject>,
    spacing: f32,
}

impl GlassGroupHost {
    fn new(parent: &objc2_app_kit::NSView, spacing: f32) -> Option<Self> {
        let class = glass_container_class()?;
        // SAFETY: class lookup succeeded and AppKit view construction, configuration, and
        // attachment all happen on the owning window's main thread.
        let (view, content): (Retained<AnyObject>, Retained<AnyObject>) = unsafe {
            let view: Retained<AnyObject> = msg_send![class, new];
            let content: Retained<AnyObject> = msg_send![AnyClass::get(c"NSView")?, new];
            let bounds = parent.bounds();
            let _: () = msg_send![&*view, setContentView: &*content];
            let _: () = msg_send![&*view, setFrame: bounds];
            let _: () = msg_send![&*content, setFrame: bounds];
            let _: () = msg_send![&*view, setAutoresizingMask: 18usize];
            let _: () = msg_send![&*content, setAutoresizingMask: 18usize];
            let _: () = msg_send![&*view, setSpacing: f64::from(spacing)];
            let _: () = msg_send![&*view, setWantsLayer: true];
            let layer: Retained<AnyObject> = msg_send![&*view, layer];
            let _: () = msg_send![&*layer, setZPosition: 2.0f64];
            let _: () = msg_send![parent, addSubview: &*view, positioned: 1isize, relativeTo: std::ptr::null::<AnyObject>()];
            (view, content)
        };
        Some(Self { view, content, spacing })
    }

    fn update_spacing(&mut self, spacing: f32) {
        if self.spacing == spacing { return; }
        // SAFETY: the retained AppKit container remains live and updates run on the main thread.
        unsafe { let _: () = msg_send![&*self.view, setSpacing: f64::from(spacing)]; }
        self.spacing = spacing;
    }
}

fn glass_container_class() -> Option<&'static AnyClass> {
    const NAME: &std::ffi::CStr = c"ElarisGlassEffectContainerView";
    if let Some(class) = AnyClass::get(NAME) { return Some(class); }
    let mut builder = ClassBuilder::new(NAME, AnyClass::get(c"NSGlassEffectContainerView")?)?;
    unsafe extern "C-unwind" fn hit_test(view: &AnyObject, _: Sel, point: NSPoint) -> *mut AnyObject {
        // SAFETY: AppKit invokes this with a live NSGlassEffectContainerView subclass on main.
        unsafe {
            let content: *mut AnyObject = msg_send![view, contentView];
            if content.is_null() { return std::ptr::null_mut(); }
            let local: NSPoint = msg_send![&*content, convertPoint: point, fromView: view];
            let hit: *mut AnyObject = msg_send![&*content, hitTest: local];
            if hit == content { std::ptr::null_mut() } else { hit }
        }
    }
    unsafe extern "C-unwind" fn accessibility_element(_: &AnyObject, _: Sel) -> Bool { Bool::NO }
    unsafe extern "C-unwind" fn accessibility_ignored(_: &AnyObject, _: Sel) -> Bool { Bool::YES }
    // SAFETY: each callback matches the inherited public NSView/AppKit selector ABI.
    unsafe {
        builder.add_method(sel!(hitTest:), hit_test as unsafe extern "C-unwind" fn(_, _, _) -> _);
        builder.add_method(sel!(isAccessibilityElement), accessibility_element as unsafe extern "C-unwind" fn(_, _) -> _);
        builder.add_method(sel!(accessibilityIsIgnored), accessibility_ignored as unsafe extern "C-unwind" fn(_, _) -> _);
    }
    Some(builder.register())
}

impl Drop for GlassGroupHost {
    fn drop(&mut self) {
        // SAFETY: this host owns a live AppKit view and drops on the window's main thread.
        unsafe { let _: () = msg_send![&*self.view, removeFromSuperview]; }
    }
}

struct NativeButtonHost {
    button: Retained<AnyObject>,
    _target: Option<Retained<NativeButtonTarget>>,
    #[cfg(feature = "native-swiftui")]
    callback: Option<Box<NativeActionContext>>,
    kind: crate::native_view::ControlKind,
    host_id: u64,
    label: String,
    symbol: Option<String>,
    symbol_config: (Option<f64>, Option<crate::NativeSymbolWeight>, Option<crate::NativeSymbolScale>),
    tooltip: Option<String>,
    accessibility_label: Option<String>,
    style: crate::native_view::NativeStyle,
    size: crate::native_view::NativeControlSize,
    selected: bool,
    tint: Option<crate::Color>,
    value: Option<crate::NativeValue>,
    range: Option<(f64, f64)>,
    segments: Vec<String>,
    segment_symbols: Vec<Option<String>>,
    disabled_segments: Vec<usize>,
    enabled: bool,
    visible: bool,
    frame: Option<NSRect>,
    group: Option<String>,
    glass: Option<String>,
}

impl Drop for NativeButtonHost {
    fn drop(&mut self) {
        #[cfg(feature = "native-swiftui")]
        if self.kind == crate::native_view::ControlKind::SwiftUi {
            // SAFETY: clear Swift's closure before releasing the callback context; teardown runs
            // synchronously on AppKit's main thread.
            unsafe {
                elaris_swiftui_button_update(Retained::as_ptr(&self.button).cast_mut().cast(), c"".as_ptr(), std::ptr::null(), false, None, std::ptr::null_mut());
                let _: () = msg_send![&*self.button, removeFromSuperview];
            }
            return;
        }
        // SAFETY: this host owns the live AppKit button and target on the main thread.
        unsafe {
            let _: () = msg_send![&*self.button, setTarget: std::ptr::null::<AnyObject>()];
            let _: () = msg_send![&*self.button, setAction: None::<objc2::runtime::Sel>];
            let _: () = msg_send![&*self.button, removeFromSuperview];
        }
    }
}

impl NativeButtonHost {
    fn new(
        parent: &objc2_app_kit::NSView,
        key: &str,
        declaration: &crate::native_view::Declaration,
        host_id: u64,
        enabled: bool,
        actions: Arc<Mutex<Vec<NativeEvent>>>,
        wake: Waker,
    ) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        #[cfg(feature = "native-swiftui")]
        if declaration.control == crate::native_view::ControlKind::SwiftUi {
            let callback = Box::new(NativeActionContext { key: declaration.key.clone(), host_id, actions, wake });
            let title = CString::new(declaration.label.as_str()).ok()?;
            let symbol = declaration.symbol.as_deref().map(CString::new).transpose().ok()?;
            // SAFETY: the context remains boxed until Drop clears Swift's callback. Creation and
            // destruction both run on AppKit's main thread.
            let host = std::ptr::NonNull::new(unsafe { elaris_swiftui_button_create(title.as_ptr(), symbol.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()), enabled, Some(native_swiftui_pressed), (&*callback as *const NativeActionContext).cast_mut().cast()) })?;
            // SAFETY: the bridge returns one retained NSHostingView owned by this host.
            let view = unsafe { Retained::from_raw(host.as_ptr().cast::<AnyObject>()) }?;
            // SAFETY: the view and parent are live AppKit objects on the window's main thread.
            unsafe { let _: () = msg_send![parent, addSubview: &*view, positioned: 1isize, relativeTo: std::ptr::null::<AnyObject>()]; }
            return Some(Self { button: view, _target: None, callback: Some(callback), kind: declaration.control, host_id, label: declaration.label.clone(), symbol: declaration.symbol.clone(), symbol_config: symbol_config(declaration), tooltip: None, accessibility_label: None, style: declaration.style, size: declaration.size, selected: declaration.selected, tint: declaration.tint, value: declaration.value, range: declaration.range, segments: declaration.segments.clone(), segment_symbols: declaration.segment_symbols.clone(), disabled_segments: declaration.disabled_segments.clone(), enabled, visible: true, frame: None, group: None, glass: None });
        }
        // SAFETY: the target class uses a valid `NativeButtonIvars` payload and is initialized on
        // AppKit's main thread.
        let target: Retained<NativeButtonTarget> = unsafe {
            msg_send![super(mtm.alloc().set_ivars(NativeButtonIvars { key: key.to_owned(), host_id, actions, wake, control: declaration.control })), init]
        };
        let class_name = match declaration.control { crate::native_view::ControlKind::Switch => c"NSSwitch", crate::native_view::ControlKind::Slider => c"NSSlider", crate::native_view::ControlKind::Segmented => c"NSSegmentedControl", _ => c"NSButton" };
        let button_class = AnyClass::get(class_name)?;
        // SAFETY: the AppKit control's `new` initializer returns an owned native object.
        let button: Retained<AnyObject> = unsafe { msg_send![button_class, new] };
        let title_obj = NSString::from_str(&declaration.label);
        let bezel_style = native_button_bezel_style(declaration.style, AnyClass::get(c"NSGlassEffectView").is_some());
        let image = declaration.symbol.as_deref().and_then(|name| native_symbol_image(name, declaration));
        // SAFETY: AppKit objects are created and attached on the window's main thread. The host
        // retains the target for as long as the button can send its action.
        unsafe {
            match declaration.control {
                crate::native_view::ControlKind::Switch => { let _: () = msg_send![&*button, setState: if declaration.value == Some(crate::NativeValue::Boolean(true)) { 1isize } else { 0isize }]; }
                crate::native_view::ControlKind::Slider => {
                    let (min, max) = declaration.range.unwrap_or((0.0, 1.0));
                    let _: () = msg_send![&*button, setMinValue: min]; let _: () = msg_send![&*button, setMaxValue: max];
                    let value = match declaration.value { Some(crate::NativeValue::Number(v)) => v, _ => min };
                    let _: () = msg_send![&*button, setDoubleValue: value];
                    let _: () = msg_send![&*button, setContinuous: true];
                }
                crate::native_view::ControlKind::Segmented => {
                    let _: () = msg_send![&*button, setSegmentCount: declaration.segments.len() as isize];
                    for (index, label) in declaration.segments.iter().enumerate() { let text = NSString::from_str(label); let _: () = msg_send![&*button, setLabel: &*text, forSegment: index as isize]; if let Some(image) = declaration.segment_symbols.get(index).and_then(Option::as_deref).and_then(|name| native_symbol_image(name, declaration)) { let _: () = msg_send![&*button, setImage: &*image, forSegment: index as isize]; } }
                    for index in &declaration.disabled_segments { if *index < declaration.segments.len() { let _: () = msg_send![&*button, setEnabled: false, forSegment: *index as isize]; } }
                    let selected = match declaration.value { Some(crate::NativeValue::Selection(v)) => v as isize, _ => -1 };
                    let _: () = msg_send![&*button, setSelectedSegment: selected];
                }
                _ => {
                    let _: () = msg_send![&*button, setTitle: &*title_obj];
                    let _: () = msg_send![&*button, setBezelStyle: bezel_style];
                    if declaration.style == crate::native_view::NativeStyle::Toggle { let _: () = msg_send![&*button, setButtonType: 2isize]; }
                    if let Some(image) = image.as_ref() { let _: () = msg_send![&*button, setImage: &**image]; }
                    apply_button_properties(&button, declaration);
                }
            }
            let _: () = msg_send![&*button, setEnabled: enabled];
            if let Some(label) = declaration.accessibility_label.as_deref() { let s = NSString::from_str(label); let _: () = msg_send![&*button, setAccessibilityLabel: &*s]; }
            let _: () = msg_send![&*button, setWantsLayer: true];
            let button_layer: Retained<AnyObject> = msg_send![&*button, layer];
            let _: () = msg_send![&*button_layer, setZPosition: 3.0f64];
            let _: () = msg_send![&*button, setTarget: &*target];
            let _: () = msg_send![&*button, setAction: sel!(elarisNativeButtonPressed:)];
            let _: () = msg_send![parent, addSubview: &*button, positioned: 1isize, relativeTo: std::ptr::null::<AnyObject>()];
        }
        Some(Self { button, _target: Some(target), #[cfg(feature = "native-swiftui")] callback: None, kind: declaration.control, host_id, label: declaration.label.clone(), symbol: declaration.symbol.clone(), symbol_config: symbol_config(declaration), tooltip: declaration.tooltip.clone(), accessibility_label: declaration.accessibility_label.clone(), style: declaration.style, size: declaration.size, selected: declaration.selected, tint: declaration.tint, value: declaration.value, range: declaration.range, segments: declaration.segments.clone(), segment_symbols: declaration.segment_symbols.clone(), disabled_segments: declaration.disabled_segments.clone(), enabled, visible: true, frame: None, group: None, glass: None })
    }
}

fn native_button_bezel_style(style: crate::native_view::NativeStyle, glass_available: bool) -> NSBezelStyle {
    if glass_available && style == crate::native_view::NativeStyle::Glass { NSBezelStyle::Glass }
    else { NSBezelStyle::Push }
}

fn symbol_config(declaration: &crate::native_view::Declaration) -> (Option<f64>, Option<crate::NativeSymbolWeight>, Option<crate::NativeSymbolScale>) {
    (declaration.symbol_size, declaration.symbol_weight, declaration.symbol_scale)
}

fn native_symbol_image(name: &str, declaration: &crate::native_view::Declaration) -> Option<Retained<AnyObject>> {
    let name = NSString::from_str(name);
    let class = AnyClass::get(c"NSImage")?;
    // SAFETY: class lookup succeeded and this is a runtime selector availability query.
    let supported: bool = unsafe { msg_send![class, respondsToSelector: sel!(imageWithSystemSymbolName:accessibilityDescription:)] };
    if !supported { return None; }
    // Public AppKit system-symbol lookup; a missing symbol deliberately leaves the text/fallback label intact.
    // SAFETY: NSImage exposes this public symbol lookup selector on supported systems.
    let image: Option<Retained<AnyObject>> = unsafe { msg_send![class, imageWithSystemSymbolName: &*name, accessibilityDescription: std::ptr::null::<NSString>()] };
    let image = image?;
    let (point_size, weight, scale) = (declaration.symbol_size, declaration.symbol_weight, declaration.symbol_scale);
    if point_size.is_none() && weight.is_none() && scale.is_none() { return Some(image); }
    let point_size = point_size.unwrap_or(16.0);
    let Some(config_class) = AnyClass::get(c"NSImageSymbolConfiguration") else { return Some(image) };
    let weight = match weight.unwrap_or_default() { crate::NativeSymbolWeight::Ultralight => -0.8f64, crate::NativeSymbolWeight::Thin => -0.6, crate::NativeSymbolWeight::Light => -0.4, crate::NativeSymbolWeight::Regular => 0.0, crate::NativeSymbolWeight::Medium => 0.23, crate::NativeSymbolWeight::Semibold => 0.3, crate::NativeSymbolWeight::Bold => 0.4, crate::NativeSymbolWeight::Heavy => 0.56, crate::NativeSymbolWeight::Black => 0.62 };
    let scale = match scale.unwrap_or_default() { crate::NativeSymbolScale::Small => 1isize, crate::NativeSymbolScale::Medium => 2, crate::NativeSymbolScale::Large => 3 };
    // SAFETY: the configuration class and symbol image are retained AppKit objects.
    let config: Retained<AnyObject> = unsafe { msg_send![config_class, configurationWithPointSize: point_size, weight: weight, scale: scale] };
    // SAFETY: AppKit returns a retained image configured from the live symbol image.
    unsafe { msg_send![&*image, imageWithSymbolConfiguration: &*config] }
}

fn apply_button_properties(button: &AnyObject, declaration: &crate::native_view::Declaration) {
    let tooltip = declaration.tooltip.as_deref().map(NSString::from_str);
    let accessibility = declaration.accessibility_label.as_deref().map(NSString::from_str);
    // SAFETY: `button` is a live AppKit control and these setters run on the main thread.
    unsafe {
        let _: () = msg_send![button, setEnabled: declaration.enabled];
        let _: () = msg_send![button, setState: if declaration.selected { 1isize } else { 0isize }];
        let _: () = msg_send![button, setControlSize: control_size_value(declaration.size)];
        let _: () = msg_send![button, setToolTip: tooltip.as_deref()];
        let _: () = msg_send![button, setAccessibilityLabel: accessibility.as_deref()];
        apply_tint(button, declaration.tint);
    }
}

fn control_size_value(size: crate::NativeControlSize) -> isize {
    match size { crate::NativeControlSize::Mini => 0, crate::NativeControlSize::Small => 1, crate::NativeControlSize::Regular => 2, crate::NativeControlSize::Large => 3 }
}

fn apply_tint(button: &AnyObject, tint: Option<crate::Color>) {
    // SAFETY: NSColor and the target control are live AppKit objects on the main thread.
    unsafe {
        if let Some(color) = tint {
            if let Some(class) = AnyClass::get(c"NSColor") {
                let nscolor: Retained<AnyObject> = msg_send![class, colorWithSRGBRed: f64::from(crate::color::srgb_encode(color.r)), green: f64::from(crate::color::srgb_encode(color.g)), blue: f64::from(crate::color::srgb_encode(color.b)), alpha: f64::from(color.a)];
                let _: () = msg_send![button, setContentTintColor: &*nscolor];
            }
        } else { let _: () = msg_send![button, setContentTintColor: std::ptr::null::<AnyObject>()]; }
    }
}

#[cfg(feature = "native-swiftui")]
struct NativeActionContext {
    key: String,
    host_id: u64,
    actions: Arc<Mutex<Vec<NativeEvent>>>,
    wake: Waker,
}

#[cfg(feature = "native-swiftui")]
unsafe extern "C" fn native_swiftui_pressed(context: *mut c_void) {
    if context.is_null() { return; }
    // SAFETY: Swift only calls this with the boxed context supplied at creation. Drop clears the
    // callback synchronously before the box is released.
    let context = unsafe { &*context.cast::<NativeActionContext>() };
    queue_native_event(&context.actions, NativeEvent::Press(context.key.clone(), context.host_id));
    (context.wake)();
}

#[cfg(feature = "native-swiftui")]
unsafe extern "C" {
    fn elaris_swiftui_button_create(title: *const std::ffi::c_char, symbol: *const std::ffi::c_char, enabled: bool, action: Option<unsafe extern "C" fn(*mut c_void)>, context: *mut c_void) -> *mut c_void;
    fn elaris_swiftui_button_update(host: *mut c_void, title: *const std::ffi::c_char, symbol: *const std::ffi::c_char, enabled: bool, action: Option<unsafe extern "C" fn(*mut c_void)>, context: *mut c_void);
}

struct NativeButtonIvars {
    key: String,
    host_id: u64,
    actions: Arc<Mutex<Vec<NativeEvent>>>,
    wake: Waker,
    control: crate::native_view::ControlKind,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ElarisNativeButtonTarget"]
    #[ivars = NativeButtonIvars]
    struct NativeButtonTarget;

    impl NativeButtonTarget {
        #[unsafe(method(elarisNativeButtonPressed:))]
        fn pressed(&self, sender: Option<&AnyObject>) {
            let ivars = self.ivars();
            let event = match (ivars.control, sender) {
                // SAFETY: AppKit invokes this selector with the active control as sender.
                (crate::native_view::ControlKind::Switch, Some(sender)) => { let state: isize = unsafe { msg_send![sender, state] }; NativeEvent::Value(ivars.key.clone(), ivars.host_id, crate::NativeValue::Boolean(state == 1)) },
                // SAFETY: the sender is a live NSSlider supplied by AppKit.
                (crate::native_view::ControlKind::Slider, Some(sender)) => NativeEvent::Value(ivars.key.clone(), ivars.host_id, crate::NativeValue::Number(unsafe { msg_send![sender, doubleValue] })),
                // SAFETY: the sender is a live NSSegmentedControl supplied by AppKit.
                (crate::native_view::ControlKind::Segmented, Some(sender)) => { let index: isize = unsafe { msg_send![sender, selectedSegment] }; if index < 0 { return; } NativeEvent::Value(ivars.key.clone(), ivars.host_id, crate::NativeValue::Selection(index as usize)) },
                _ => NativeEvent::Press(ivars.key.clone(), ivars.host_id),
            };
            queue_native_event(&ivars.actions, event);
            (ivars.wake)();
        }
    }
);

#[cfg(test)]
mod native_button_tests {
    use super::*;

    #[test]
    fn native_button_uses_liquid_glass_when_appkit_supports_it() {
        assert_eq!(native_button_bezel_style(crate::native_view::NativeStyle::Glass, true), NSBezelStyle::Glass);
    }

    #[test]
    fn native_button_keeps_standard_bezel_on_older_macos() {
        assert_eq!(native_button_bezel_style(crate::native_view::NativeStyle::Glass, false), NSBezelStyle::Push);
    }

    #[test]
    fn queued_callbacks_from_replaced_native_hosts_are_discarded() {
        let mut events = vec![NativeEvent::Press("reload".into(), 4), NativeEvent::Value("reload".into(), 4, crate::NativeValue::Boolean(true)), NativeEvent::Value("other".into(), 9, crate::NativeValue::Number(0.5))];
        retain_live_native_events(&mut events, |key| match key { "reload" => Some(5), "other" => Some(9), _ => None });
        assert_eq!(events.len(), 1);
        assert!(matches!(events[0], NativeEvent::Value(ref key, 9, crate::NativeValue::Number(0.5)) if key == "other"));
    }

    #[test]
    fn continuous_slider_callbacks_coalesce_to_one_pending_value_per_host() {
        let queue = Arc::new(Mutex::new(Vec::new()));
        queue_native_event(&queue, NativeEvent::Value("zoom".into(), 12, crate::NativeValue::Number(0.2)));
        queue_native_event(&queue, NativeEvent::Value("zoom".into(), 12, crate::NativeValue::Number(0.4)));
        queue_native_event(&queue, NativeEvent::Value("zoom".into(), 13, crate::NativeValue::Number(0.8)));
        let queue = queue.lock().unwrap_or_else(|p| p.into_inner());
        assert_eq!(queue.len(), 2);
        assert!(matches!(queue[0], NativeEvent::Value(ref key, 12, crate::NativeValue::Number(0.4)) if key == "zoom"));
    }
}

struct Embedded {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    container: Retained<AnyObject>,
    content: Retained<AnyObject>,
    layer: Retained<AnyObject>,
    device: crate::compose::DeviceKey,
    srgb: bool,
    geometry: Option<(NSRect, f64, u32, usize, crate::ColorScheme)>,
    group: Option<String>,
    pending: Option<(wgpu::SurfaceTexture, crate::runtime::SubtreeCapture)>,
    /// Drawn this frame; presented by [`Hosts::present_drawn`] inside the window's transaction.
    drawn: Option<wgpu::SurfaceTexture>,
}

/// Suspends Core Animation's implicit animations until dropped, so the layer jumps to its new
/// bounds with the drawable instead of tweening a stale one.
struct NoActions;

impl NoActions {
    fn begin() -> Self {
        // SAFETY: CATransaction class methods on the main thread, balanced by `drop`.
        unsafe {
            if let Some(t) = AnyClass::get(c"CATransaction") {
                let _: () = msg_send![t, begin];
                let _: () = msg_send![t, setDisableActions: true];
            }
        }
        Self
    }
}

impl Drop for NoActions {
    fn drop(&mut self) {
        // SAFETY: closes the transaction `begin` opened.
        unsafe {
            if let Some(t) = AnyClass::get(c"CATransaction") {
                let _: () = msg_send![t, commit];
            }
        }
    }
}

impl Drop for Embedded {
    fn drop(&mut self) {
        // SAFETY: the window host owns this view on the AppKit main thread.
        unsafe { let _: () = msg_send![&*self.container, removeFromSuperview]; }
    }
}

impl Embedded {
    fn new(window: &winit::window::Window, gpu: &Gpu, device: crate::compose::DeviceKey, size: (u32, u32), srgb: bool) -> Option<Self> {
        let parent = super::content_view(window)?;
        let host_class = crate::system_material::macos::host_class()?;
        let glass = AnyClass::get(c"NSGlassEffectView");
        // SAFETY: all AppKit objects are created and used on the window event thread. The
        // wrapper opts out of hit testing so the existing winit view handles input and IME.
        let (container, content, layer): (Retained<AnyObject>, Retained<AnyObject>, Retained<AnyObject>) = unsafe {
            let container: Retained<AnyObject> = msg_send![host_class, new];
            let effect: Retained<AnyObject> = msg_send![glass.or_else(|| AnyClass::get(c"NSVisualEffectView"))?, new];
            let content: Retained<AnyObject> = msg_send![AnyClass::get(c"NSView")?, new];
            let layer: Retained<AnyObject> = msg_send![AnyClass::get(c"CAMetalLayer")?, new];
            let _: () = msg_send![&*layer, setOpaque: false];
            // The content view autoresizes with its container, ahead of the drawable that
            // matches the new size. Pinned to the top left, that frame shows the old pixels
            // at their own size instead of stretching them across the new one.
            let gravity = NSString::from_str("topLeft");
            let _: () = msg_send![&*layer, setContentsGravity: &*gravity];
            let _: () = msg_send![&*content, setLayer: &*layer];
            let _: () = msg_send![&*content, setWantsLayer: true];
            if glass.is_some() {
                let _: () = msg_send![&*effect, setContentView: &*content];
            } else {
                let _: () = msg_send![&*effect, setBlendingMode: 1isize]; // WithinWindow
                let _: () = msg_send![&*effect, setMaterial: 6isize]; // Popover
                let _: () = msg_send![&*effect, addSubview: &*content];
            }
            // Width and height sizable, relative to the enclosing view.
            let _: () = msg_send![&*content, setAutoresizingMask: 18usize];
            let _: () = msg_send![&*effect, setAutoresizingMask: 18usize];
            let _: () = msg_send![&*container, setWantsLayer: true];
            let backing: Retained<AnyObject> = msg_send![&*container, layer];
            // The window material host puts the main Metal layer at z = 1.
            let _: () = msg_send![&*backing, setZPosition: 2.0f64];
            let _: () = msg_send![&*container, addSubview: &*effect];
            (container, content, layer)
        };
        // SAFETY: the retained layer outlives the surface (field drop order) and is used on
        // the window thread.
        let surface = unsafe {
            gpu.instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(
                Retained::as_ptr(&layer).cast_mut().cast(),
            )).ok()?
        };
        let (mut config, alpha) = crate::window::surface_config(&surface, &gpu.adapter, size, srgb, false)?;
        config.alpha_mode = alpha?;
        crate::window::configure(&surface, gpu, &config).ok()?;
        // SAFETY: addSubview:positioned:relativeTo: accepts NSWindowAbove and nil.
        unsafe {
            let _: () = msg_send![&*parent, addSubview: &*container, positioned: 1isize, relativeTo: std::ptr::null::<AnyObject>()];
        }
        Some(Self { surface, config, container, content, layer, device, srgb, geometry: None, group: None, pending: None, drawn: None })
    }
}

impl Hosts {
    pub(crate) fn is_empty(&self) -> bool {
        self.by_key.is_empty() && self.native_by_key.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        self.by_key.clear();
        self.glass_groups.clear();
        self.native_by_key.clear();
        self.native_actions.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
    }

    pub(crate) fn take_native_actions(&mut self) -> Vec<NativeEvent> {
        let events = std::mem::take(&mut *self.native_actions.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
        for event in &events {
            if let NativeEvent::Value(key, host_id, value) = event
                && let Some(host) = self.native_by_key.get_mut(key).filter(|host| host.host_id == *host_id)
            {
                host.value = Some(*value);
            }
        }
        events
    }

    pub(crate) fn prepare(
        &mut self,
        window: &winit::window::Window,
        gpu: &Gpu,
        renderer: &mut Renderer,
        rt: &mut RuntimeCore,
        wake: Waker,
    ) {
        self.prepare_glass_groups(window, rt);
        self.prepare_native_views(window, rt, wake);
        if gpu.is_lost() {
            self.by_key.clear();
            self.glass_groups.clear();
            self.sync_native_view_hierarchy(window, rt);
            rt.repaint_hosted_glass(Vec::new());
            return;
        }
        if rt.native_glass().is_empty() {
            self.by_key.clear();
            self.sync_native_view_hierarchy(window, rt);
            rt.repaint_hosted_glass(Vec::new());
            return;
        }
        let declarations = rt.native_glass().to_vec();
        let mut ready = Vec::with_capacity(declarations.len());
        let mut seen = HashSet::with_capacity(declarations.len());
        for (order, (key, radius, scheme)) in declarations.into_iter().enumerate() {
            if !seen.insert(key) { continue; }
            let Some(node) = rt.native_glass_node(key) else { continue };
            let group = rt.native_glass_group_for_node(node).and_then(|(group_key, _)| {
                self.glass_groups
                    .get(group_key)
                    .map(|host| (group_key.to_owned(), Retained::clone(&host.content)))
            });
            if self.prepare_draw(key, radius, scheme, order, group, window, gpu, renderer, rt) {
                ready.push((key, node));
            }
        }

        // Failed and unmounted hosts release their swapchains and remove their views before
        // the parent drawable is encoded. Its normal paint pass covers all of those subtrees.
        self.by_key.retain(|key, _| ready.iter().any(|(active, _)| active == key));
        self.sync_native_view_hierarchy(window, rt);
        rt.repaint_hosted_glass(ready.into_iter().map(|(_, node)| node).collect());
    }

    fn prepare_glass_groups(&mut self, window: &winit::window::Window, rt: &RuntimeCore) {
        let Some(parent) = super::content_view(window) else {
            self.glass_groups.clear();
            return;
        };
        let declarations = rt.native_glass_groups().to_vec();
        let mut active = HashSet::with_capacity(declarations.len());
        for (key, spacing) in declarations {
            if !active.insert(key.clone()) { continue; }
            if let Some(group) = self.glass_groups.get_mut(&key) {
                group.update_spacing(spacing);
            } else if let Some(group) = GlassGroupHost::new(&parent, spacing) {
                self.glass_groups.insert(key, group);
            }
        }
        self.glass_groups.retain(|key, _| active.contains(key));
    }

    fn prepare_native_views(&mut self, window: &winit::window::Window, rt: &mut RuntimeCore, wake: Waker) {
        let mut seen = HashSet::with_capacity(rt.native_views().len());
        let mut declared = HashSet::with_capacity(rt.native_views().len());
        let mut hosted = Vec::new();
        let Some(parent) = super::content_view(window) else {
            self.native_by_key.clear();
            rt.repaint_hosted_native_views(Vec::new());
            return;
        };
        for declaration in rt.native_views() {
            if !declared.insert(declaration.key.as_str()) { continue; }
            if rt.native_view_node(&declaration.key).is_none() { continue; }
            if declaration.control == crate::native_view::ControlKind::AppKitButton
                && self.native_by_key.get(&declaration.key).is_none_or(|host| host.symbol != declaration.symbol || host.symbol_config != symbol_config(declaration))
                && declaration.symbol.as_deref().is_some_and(|name| native_symbol_image(name, declaration).is_none())
            {
                self.native_by_key.remove(&declaration.key);
                continue;
            }
            seen.insert(declaration.key.as_str());
            let visible = rt.native_view_visible(&declaration.key);
            let mut rect = rt.native_view_rect(&declaration.key).unwrap_or([0.0; 4]);
            if let Some(width) = declaration.width { rect[2] = width; }
            if let Some(height) = declaration.height { rect[3] = height; }
            let enabled = rt.native_view_enabled(&declaration.key) && declaration.enabled;
            if self.native_by_key.get(&declaration.key).is_some_and(|host| host.kind != declaration.control) {
                self.native_by_key.remove(&declaration.key);
            }
            if !self.native_by_key.contains_key(&declaration.key) {
                if !visible || rect[2] <= 0.0 || rect[3] <= 0.0 { continue; }
                self.next_native_host_id = self.next_native_host_id.wrapping_add(1).max(1);
                let Some(host) = NativeButtonHost::new(&parent, &declaration.key, declaration, self.next_native_host_id, enabled, Arc::clone(&self.native_actions), wake.clone()) else { continue };
                self.native_by_key.insert(declaration.key.clone(), host);
            }
            let Some(host) = self.native_by_key.get_mut(&declaration.key) else { continue };
            if host.visible != visible {
                // SAFETY: the retained button is live and AppKit is on its main thread.
                unsafe { let _: () = msg_send![&*host.button, setHidden: !visible]; }
                host.visible = visible;
            }
            if !visible || rect[2] <= 0.0 || rect[3] <= 0.0 { continue; }
            let changed = host.label != declaration.label || host.enabled != enabled || host.symbol != declaration.symbol || host.symbol_config != symbol_config(declaration) || host.tooltip != declaration.tooltip || host.accessibility_label != declaration.accessibility_label || host.style != declaration.style || host.size != declaration.size || host.selected != declaration.selected || host.tint != declaration.tint || host.value != declaration.value || host.range != declaration.range || host.segments != declaration.segments || host.segment_symbols != declaration.segment_symbols || host.disabled_segments != declaration.disabled_segments;
            if changed {
                #[cfg(feature = "native-swiftui")]
                if declaration.control == crate::native_view::ControlKind::SwiftUi {
                    if let (Ok(title), Ok(symbol)) = (CString::new(declaration.label.as_str()), declaration.symbol.as_deref().map(CString::new).transpose()) {
                        let context = host.callback.as_deref_mut().map_or(std::ptr::null_mut(), |value| (value as *mut NativeActionContext).cast());
                        // SAFETY: the view and callback context are owned by this main-thread host.
                        unsafe { elaris_swiftui_button_update(Retained::as_ptr(&host.button).cast_mut().cast(), title.as_ptr(), symbol.as_ref().map_or(std::ptr::null(), |value| value.as_ptr()), enabled, Some(native_swiftui_pressed), context); }
                    }
                } else if declaration.control == crate::native_view::ControlKind::AppKitButton {
                    update_appkit_button(host, declaration, enabled);
                } else {
                    update_native_value_control(host, declaration, enabled);
                }
                #[cfg(not(feature = "native-swiftui"))]
                if declaration.control == crate::native_view::ControlKind::AppKitButton {
                    update_appkit_button(host, declaration, enabled);
                }
                #[cfg(not(feature = "native-swiftui"))]
                if declaration.control != crate::native_view::ControlKind::AppKitButton { update_native_value_control(host, declaration, enabled); }
                host.label.clone_from(&declaration.label);
                #[cfg(feature = "native-swiftui")]
                host.symbol.clone_from(&declaration.symbol);
                host.symbol_config = symbol_config(declaration);
                host.enabled = enabled;
                host.tooltip.clone_from(&declaration.tooltip);
                host.accessibility_label.clone_from(&declaration.accessibility_label);
                host.style = declaration.style;
                host.size = declaration.size;
                host.selected = declaration.selected;
                host.tint = declaration.tint;
                host.value = declaration.value;
                host.range = declaration.range;
                host.segments.clone_from(&declaration.segments);
                host.segment_symbols.clone_from(&declaration.segment_symbols);
                host.disabled_segments.clone_from(&declaration.disabled_segments);
                #[cfg(not(feature = "native-swiftui"))]
                host.symbol.clone_from(&declaration.symbol);
                host.symbol_config = symbol_config(declaration);
            }
            hosted.extend(rt.native_view_subtree(&declaration.key));
        }
        self.native_by_key.retain(|key, _| seen.contains(key.as_str()));
        let live_hosts = &self.native_by_key;
        let mut pending_actions = self.native_actions.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        retain_live_native_events(&mut pending_actions, |key| live_hosts.get(key).map(|host| host.host_id));
        rt.repaint_hosted_native_views(hosted);
    }

    fn sync_native_view_hierarchy(&mut self, window: &winit::window::Window, rt: &RuntimeCore) {
        let Some(parent) = super::content_view(window) else { return };
        for declaration in rt.native_views() {
            let Some(node) = rt.native_view_node(&declaration.key) else { continue };
            let Some(host) = self.native_by_key.get_mut(&declaration.key) else { continue };
            let Some(mut rect) = rt.native_view_rect(&declaration.key) else { continue };
            if let Some(width) = declaration.width { rect[2] = width; }
            if let Some(height) = declaration.height { rect[3] = height; }
            if !rt.native_view_visible(&declaration.key) || rect[2] <= 0.0 || rect[3] <= 0.0 { continue; }

            let group = rt.native_glass_group_for_node(node).and_then(|(key, _)| {
                self.glass_groups.get(key).map(|group| (key.to_owned(), Retained::clone(&group.content)))
            });
            let glass = rt.native_glass_ancestor_for_node(node).and_then(|key| {
                self.by_key.get(key).map(|surface| (key.to_owned(), Retained::clone(&surface.content)))
            });
            let next_group = group.as_ref().map(|(key, _)| key.clone());
            let next_glass = glass.as_ref().map(|(key, _)| key.clone());
            let destination = glass.map(|(_, content)| content).or_else(|| group.map(|(_, content)| content));

            if host.group != next_group || host.glass != next_glass {
                // SAFETY: live controls move among the window, group content, and the owning
                // glass surface's content view on the AppKit main thread.
                unsafe {
                    let _: () = msg_send![&*host.button, removeFromSuperview];
                    if let Some(content) = destination.as_ref() {
                        let _: () = msg_send![&**content, addSubview: &*host.button, positioned: 1isize, relativeTo: std::ptr::null::<AnyObject>()];
                    } else {
                        let _: () = msg_send![&*parent, addSubview: &*host.button, positioned: 1isize, relativeTo: std::ptr::null::<AnyObject>()];
                    }
                }
                host.group = next_group;
                host.glass = next_glass;
            }

            let mut frame = frame_for_rect(parent.bounds(), parent.isFlipped(), rect);
            if let Some(content) = destination.as_ref() {
                // Convert committed window-content geometry into the native parent. AppKit
                // accounts for the surface origin and the destination view's flipped state.
                // SAFETY: both views are live on the AppKit main thread, and this public NSView
                // conversion leaves the supplied rectangle in the destination view's coordinates.
                frame = unsafe { msg_send![&**content, convertRect: frame, fromView: &*parent] };
            }
            if host.frame != Some(frame) {
                // SAFETY: the retained control is a child of the selected destination view.
                unsafe { let _: () = msg_send![&*host.button, setFrame: frame]; }
                host.frame = Some(frame);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_draw(
        &mut self,
        key: &'static str,
        radius: u32,
        scheme: crate::ColorScheme,
        order: usize,
        group: Option<(String, Retained<AnyObject>)>,
        window: &winit::window::Window,
        gpu: &Gpu,
        renderer: &mut Renderer,
        rt: &mut RuntimeCore,
    ) -> bool {
        if gpu.is_lost() { return false; }
        let Ok(capture) = rt.prepare_subtree_capture(key) else { return false };
        if capture.has_surfaces || capture.size.0.max(capture.size.1) > gpu.device.limits().max_texture_dimension_2d {
            return false;
        }
        // Both rectangles are in window device pixels. Only overlapping panels need
        // the parent-pass fallback; a sibling above or beside a page can use AppKit.
        if !rt.is_glass_overlay(key) && rt.surfaces.iter().any(|draw| overlaps_surface(capture.origin_px, capture.size, draw.rect)) {
            return false;
        }
        let device = renderer.device_key();
        if self.by_key.get(key).is_some_and(|host| host.device != device || host.srgb != capture.srgb_blend) {
            self.by_key.remove(key);
        }
        let host = match self.by_key.entry(key) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let Some(host) = Embedded::new(window, gpu, device, capture.size, capture.srgb_blend) else { return false };
                entry.insert(host)
            }
        };
        let scale = window.scale_factor();
        let Some(parent) = super::content_view(window) else { return false };
        let next_group = group.as_ref().map(|(key, _)| key.clone());
        if host.group != next_group {
            // SAFETY: these live views are moved between parent and group content on AppKit's main thread.
            unsafe {
                let _: () = msg_send![&*host.container, removeFromSuperview];
                if let Some((_, content)) = group.as_ref() {
                    let _: () = msg_send![&**content, addSubview: &*host.container, positioned: 1isize, relativeTo: std::ptr::null::<AnyObject>()];
                } else {
                    let _: () = msg_send![&*parent, addSubview: &*host.container, positioned: 1isize, relativeTo: std::ptr::null::<AnyObject>()];
                }
            }
            host.group = next_group;
        }
        let (bounds, flipped) = match group.as_ref() {
            Some((_, content)) => {
                // SAFETY: the retained group content is a live NSView on the window's main thread.
                let (bounds, flipped): (NSRect, Bool) = unsafe {
                    (msg_send![&**content, bounds], msg_send![&**content, isFlipped])
                };
                (bounds, flipped.as_bool())
            }
            None => (parent.bounds(), parent.isFlipped()),
        };
        let frame = frame_in_parent(bounds, flipped, capture.origin_px, capture.size, scale);
        let geometry = (frame, scale, radius, order, scheme);
        if host.geometry.map_or(crate::ColorScheme::System, |previous| previous.4) != scheme {
            super::appearance::set_object_appearance(&host.container, scheme);
        }
        // Held until the new drawable is configured, so neither the frame change nor the resize
        // that follows tweens: the glass jumps with its content instead of animating around it.
        let _guard = NoActions::begin();
        if host.geometry != Some(geometry) {
            // SAFETY: the host owns these live AppKit objects on the main thread.
            unsafe {
                let _: () = msg_send![&*host.container, setFrame: frame];
                // The glass view and its content are sized to the container by hand: left to
                // autoresizing, they trail a frame change and clip the content against stale bounds.
                let bounds: NSRect = msg_send![&*host.container, bounds];
                let views: Retained<objc2_foundation::NSArray<AnyObject>> = msg_send![&*host.container, subviews];
                if let Some(effect) = views.firstObject() {
                    let _: () = msg_send![&*effect, setFrame: bounds];
                    let _: () = msg_send![&*host.content, setFrame: bounds];
                }
                let _: () = msg_send![&*host.layer, setContentsScale: scale];
                let backing: Retained<AnyObject> = msg_send![&*host.container, layer];
                let _: () = msg_send![&*backing, setZPosition: 2.0 + order as f64];
                let views: Retained<objc2_foundation::NSArray<AnyObject>> = msg_send![&*host.container, subviews];
                if let Some(effect) = views.firstObject()
                    && let Some(glass) = AnyClass::get(c"NSGlassEffectView")
                    && msg_send![&*effect, isKindOfClass: glass]
                {
                    let _: () = msg_send![&*effect, setCornerRadius: f64::from(radius)];
                }
            }
            host.geometry = Some(geometry);
        }
        if (host.config.width, host.config.height) != capture.size {
            let mut config = host.config.clone();
            (config.width, config.height) = capture.size;
            if crate::window::configure(&host.surface, gpu, &config).is_err() {
                return false;
            }
            host.config = config;
        }
        // Presented with the window's own drawable (`present_drawn`), in one transaction with the
        // page layers and the main frame; wgpu reads this flag when it acquires the drawable.
        super::present_with_transaction(&host.surface, true);
        let drawable = match host.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            _ => return false,
        };
        host.pending = Some((drawable, capture));
        true
    }

    /// Draws after the parent frame has been submitted. The shared renderer's instance buffer,
    /// glyph atlas and image textures can then be reused without racing the parent's queued work.
    pub(crate) fn draw_pending(&mut self, gpu: &Gpu, renderer: &mut Renderer, rt: &mut RuntimeCore) {
        if gpu.is_lost() { self.clear(); return; }
        for host in self.by_key.values_mut() {
            let Some((drawable, capture)) = host.pending.take() else { continue };
            let format = crate::window::blend_target(host.config.format, capture.srgb_blend);
            let target = drawable.texture.create_view(&wgpu::TextureViewDescriptor {
                format: (format != host.config.format).then_some(format),
                ..Default::default()
            });
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            renderer.draw_subtree(&gpu.device, &gpu.queue, &mut rt.images, &mut rt.text.atlas, &capture, format, &target, &mut encoder);
            renderer.submit(&gpu.queue, encoder);
            if gpu.is_lost() { return; }
            host.drawn = Some(drawable);
        }
    }

    /// Presents what `draw_pending` drew. Call it inside the window's present transaction so the
    /// glass lands on screen on the same frame as the main layer and any page layers.
    pub(crate) fn present_drawn(&mut self, gpu: &Gpu) {
        for host in self.by_key.values_mut() {
            if let Some(drawable) = host.drawn.take() {
                if gpu.is_lost() { return; }
                gpu.queue.present(drawable);
            }
        }
    }
}

fn update_appkit_button(host: &NativeButtonHost, declaration: &crate::native_view::Declaration, enabled: bool) {
    let button: &AnyObject = &host.button;
    // SAFETY: the retained NSButton is live and AppKit is on its main thread.
    unsafe {
        if host.label != declaration.label { let title = NSString::from_str(&declaration.label); let _: () = msg_send![button, setTitle: &*title]; }
        if host.style != declaration.style {
            let _: () = msg_send![button, setBezelStyle: native_button_bezel_style(declaration.style, AnyClass::get(c"NSGlassEffectView").is_some())];
            let _: () = msg_send![button, setButtonType: if declaration.style == crate::native_view::NativeStyle::Toggle { 2isize } else { 0isize }];
        }
        if host.symbol != declaration.symbol || host.symbol_config != symbol_config(declaration) { let image = declaration.symbol.as_deref().and_then(|name| native_symbol_image(name, declaration)); let _: () = msg_send![button, setImage: image.as_deref()]; }
        if host.enabled != enabled { let _: () = msg_send![button, setEnabled: enabled]; }
        if host.selected != declaration.selected { let _: () = msg_send![button, setState: if declaration.selected { 1isize } else { 0isize }]; }
        if host.size != declaration.size { let size = control_size_value(declaration.size); let _: () = msg_send![button, setControlSize: size]; }
        if host.tooltip != declaration.tooltip { let value = declaration.tooltip.as_deref().map(NSString::from_str); let _: () = msg_send![button, setToolTip: value.as_deref()]; }
        if host.accessibility_label != declaration.accessibility_label { let value = declaration.accessibility_label.as_deref().map(NSString::from_str); let _: () = msg_send![button, setAccessibilityLabel: value.as_deref()]; }
        if host.tint != declaration.tint { apply_tint(button, declaration.tint); }
    }
}

fn update_native_value_control(host: &NativeButtonHost, declaration: &crate::native_view::Declaration, enabled: bool) {
    let button: &AnyObject = &host.button;
    let enabled_changed = host.enabled != enabled;
    let value_changed = host.value != declaration.value;
    let range_changed = host.range != declaration.range;
    let segments_changed = host.segments != declaration.segments;
    let symbols_changed = host.segment_symbols != declaration.segment_symbols;
    let disabled_segments_changed = host.disabled_segments != declaration.disabled_segments;
    // SAFETY: the retained native value control is live and updates run on AppKit's main thread.
    unsafe {
        if enabled_changed { let _: () = msg_send![button, setEnabled: enabled]; }
        match declaration.control {
            crate::native_view::ControlKind::Switch => if value_changed && let Some(crate::NativeValue::Boolean(value)) = declaration.value { let _: () = msg_send![button, setState: if value { 1isize } else { 0isize }]; },
            crate::native_view::ControlKind::Slider => {
                if range_changed && let Some((min, max)) = declaration.range { let _: () = msg_send![button, setMinValue: min]; let _: () = msg_send![button, setMaxValue: max]; }
                if value_changed && let Some(crate::NativeValue::Number(value)) = declaration.value { let _: () = msg_send![button, setDoubleValue: value]; }
            }
            crate::native_view::ControlKind::Segmented => {
                if segments_changed || symbols_changed {
                    let _: () = msg_send![button, setSegmentCount: declaration.segments.len() as isize];
                    for (index, label) in declaration.segments.iter().enumerate() {
                        if segments_changed { let label = NSString::from_str(label); let _: () = msg_send![button, setLabel: &*label, forSegment: index as isize]; }
                        let image = declaration.segment_symbols.get(index).and_then(Option::as_deref).and_then(|name| native_symbol_image(name, declaration));
                        let _: () = msg_send![button, setImage: image.as_deref(), forSegment: index as isize];
                    }
                }
                if disabled_segments_changed || enabled_changed { for index in 0..declaration.segments.len() { let enabled = enabled && !declaration.disabled_segments.contains(&index); let _: () = msg_send![button, setEnabled: enabled, forSegment: index as isize]; } }
                if value_changed && let Some(crate::NativeValue::Selection(value)) = declaration.value { let selected = if value < declaration.segments.len() { value as isize } else { -1 }; let _: () = msg_send![button, setSelectedSegment: selected]; }
            }
            _ => {}
        }
    }
}

fn overlaps_surface([x, y]: [f32; 2], size: (u32, u32), [left, top, width, height]: [f32; 4]) -> bool {
    x < left + width && left < x + size.0 as f32 && y < top + height && top < y + size.1 as f32
}

fn frame_in_parent(bounds: NSRect, flipped: bool, origin: [f32; 2], size: (u32, u32), scale: f64) -> NSRect {
    let width = f64::from(size.0) / scale;
    let height = f64::from(size.1) / scale;
    let x = f64::from(origin[0]) / scale;
    let y = f64::from(origin[1]) / scale;
    NSRect::new(
        NSPoint::new(bounds.origin.x + x, bounds.origin.y + if flipped { y } else { bounds.size.height - y - height }),
        NSSize::new(width, height),
    )
}

fn frame_for_rect(bounds: NSRect, flipped: bool, rect: [f32; 4]) -> NSRect {
    let (x, y, width, height) = (f64::from(rect[0]), f64::from(rect[1]), f64::from(rect[2]), f64::from(rect[3]));
    NSRect::new(
        NSPoint::new(bounds.origin.x + x, bounds.origin.y + if flipped { y } else { bounds.size.height - y - height }),
        NSSize::new(width, height),
    )
}

#[cfg(test)]
mod tests {
    use super::{NSPoint, NSRect, NSSize, frame_for_rect, frame_in_parent};

    #[test]
    fn glass_clear_of_a_native_page_can_stay_hosted() {
        let page = [400.0, 112.0, 1600.0, 1200.0];
        let overlaps = |origin, size| super::overlaps_surface(origin, size, page);
        assert!(!overlaps([720.0, 28.0], (960, 68)));
        assert!(!overlaps([0.0, 200.0], (400, 80)));
        assert!(overlaps([720.0, 45.0], (960, 68)));
        assert!(overlaps([600.0, 200.0], (800, 400)));
    }

    #[test]
    fn frame_converts_pixels_to_parent_points() {
        let bounds = NSRect::new(NSPoint::new(5.0, 10.0), NSSize::new(400.0, 300.0));
        let flipped = frame_in_parent(bounds, true, [20.0, 60.0], (100, 40), 2.0);
        let standard = frame_in_parent(bounds, false, [20.0, 60.0], (100, 40), 2.0);
        assert_eq!(flipped, NSRect::new(NSPoint::new(15.0, 40.0), NSSize::new(50.0, 20.0)));
        assert_eq!(standard.origin, NSPoint::new(15.0, 260.0));
    }

    #[test]
    fn native_control_frame_uses_committed_layout_points_in_both_view_coordinates() {
        let bounds = NSRect::new(NSPoint::new(5.0, 10.0), NSSize::new(400.0, 300.0));
        let rect = [20.0, 60.0, 100.0, 30.0];
        assert_eq!(frame_for_rect(bounds, true, rect), NSRect::new(NSPoint::new(25.0, 70.0), NSSize::new(100.0, 30.0)));
        assert_eq!(frame_for_rect(bounds, false, rect), NSRect::new(NSPoint::new(25.0, 220.0), NSSize::new(100.0, 30.0)));
    }
}
