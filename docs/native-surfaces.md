# Native Elaris UI surfaces

Elaris UI renders the content of native surfaces. AppKit owns native window and material
behavior; browser state and component rendering remain in Rust.

## Hosting modes today

| Mode | Implementation | Ownership and limits |
| --- | --- | --- |
| Application window | The normal Elaris UI window host | One window runtime and wgpu surface. |
| Native popover | `OverlayOptions::popover` on macOS | The overlay backend moves its existing Elaris view into an AppKit `NSPopover` controller. AppKit manages presentation, outside-click dismissal, and popover animation. The hidden source window and its bridge remain alive so the original wgpu surface and input path are reused. |
| Embedded renderer | `LayerHost` over a caller-owned `CAMetalLayer` | Renders a real Elaris runtime into an external layer. It currently creates its own runtime, renderer, and GPU device; it is not a shared browser-window overlay host. The caller owns native view creation and event delivery. |
| In-window overlay | Ordinary Elaris elements in the window tree | Shares the browser runtime, layout, state, input and animation clock. |
| Embedded native glass | `Cx::native_glass` on macOS | Each mounted key can draw into its own AppKit view in the same window. The window shares the runtime and GPU and paints the subtree itself if hosting fails. |

## Native popovers

Use the Elaris element's screen bounds as the anchor. Coordinates are logical points from the
primary display's top-left, the same space reported by `El::on_screen_layout`. The overlay host
converts them to AppKit screen coordinates and resolves the owning visible window. Do not create
an `NSWindow`, controller, Metal layer, event handler or display callback in a browser component.

```rust
let native = NativePopover::new(anchor_bounds)
    .edge(PopoverEdge::Bottom)
    .scheme(ColorScheme::System);

let spec = OverlaySpec::new("Downloads", (360.0, 420.0), downloads_view)
    .options(OverlayOptions {
        popover: Some(native),
        input: OverlayInput::All,
        ..OverlayOptions::default()
    });
```

The popover is transient. AppKit dismisses it on Escape and outside clicks; dismissal is reported
back through the overlay's existing hidden lifecycle. Resizing reuses the presented host. Each
presentation gets a fresh AppKit popover because a closed AppKit popover retains controller and
frame state. Dropping the overlay detaches the delegate before closing and returns the Elaris view
to its source panel. `NativePopover::new` defaults to below the anchor and uses
`ColorScheme::System`, which inherits an app-level appearance override when set and otherwise
follows macOS. AppKit can flip the requested side when screen space is limited. Callers with a
known owner can set `owner_window_number`; AppKit then anchors only to that visible window and
refuses to fall back to an overlapping window if it is gone. Callers without an owner retain the
front-to-back coordinate lookup.

## Glass and embedded content

The renderer's current native-material path inserts `NSGlassEffectView` and
`NSVisualEffectView` instances beneath the window's single wgpu layer. This is appropriate for a
material behind an Elaris element. It does not let a material view sample browser pixels from
that wgpu layer and then place Elaris-rendered children above the material: Core Animation's
ordering puts those pixels above the material view.

The centred Omnibox (including its editor and results) and Downloads use keyed embedded
glass. Their scrims, focus, input and accessibility stay in the main window. They do not
need a mirror window or a second browser runtime.

`LayerHost` proves that Elaris UI can render genuine components—including layout and input
handlers—into an externally provided Metal layer. The current API creates an independent runtime,
renderer and GPU device for that host and leaves AppKit view creation, event forwarding, focus and
IME integration to its caller. Attaching such a layer above a glass view in the existing browser
window would therefore duplicate browser state and GPU resources. The public macOS 27.2 SDK has
`NSGlassEffectView` and `NSGlassEffectContainerView`; the app's documented minimum remains macOS
14.4, so any future use needs runtime availability checks and an older-system material fallback.

## Embedded glass

On macOS a view can register multiple keyed subtrees in the parent window.

```rust
let inspector = cx.native_glass("inspector", 24, inspector_content);
let summary = cx.native_glass("summary", 16, summary_content);
```

Use stable, window-wide keys. Omit a declaration to remove its surface. The radius is in
logical points, and omitting the whole element also removes its normal layout and input.

On each parent draw, the host attempts to render the current subtree into a transparent Metal
drawable before encoding the parent drawable. Only subtrees whose native drawable was submitted
are suppressed in the parent pass. Failed, oversized, unmounted, or unsupported subtrees paint
in the parent pass with their original styles and keep their handlers, focus and accessibility.
This fallback adds no imitation glass. On older macOS, a working native surface uses
`NSVisualEffectView`.

All hosts use the parent runtime, device, queue, renderer, glyph and image atlases, and
animation sample. Each host adds one swapchain and its own draw commands. Hosts reuse views
for stable keys and reconfigure the swapchain when pixel size changes. The parent drives
display scheduling and idle behavior. Removing a keyed host, hiding or closing the window,
or tearing down its GPU releases the hosted swapchain and view.

The AppKit wrappers sit above the main Metal layer in declaration order. Declare unnested,
axis-aligned subtrees in back-to-front Elaris paint order. Their rectangular bounds clip the
native draw. Ancestor clipping and interleaving with GPU siblings are outside this API.
Use disjoint rectangles where pointer targets or fallback content could overlap. The wrapper
passes hit testing through so Elaris still determines hover, scroll, focus and accessibility.

Edit Space uses the centered dialog and an anchored `Tx::popup_menu` on macOS.
AppKit tracks that menu above native surfaces, including glass. On platforms without
native menus the picker and its dismissal layer follow the panel inside the dialog's
focus scope. Escape and outside presses dismiss the picker before the dialog.

The backend uses AppKit's `contentView` for the Metal child. A future `NSHostingView` could use
the same parent attachment and geometry while supplying its own content view and responder
routing. It would need separate rules for native hit-testing and accessibility ownership.

Run `cargo run --locked -p elaris-ui --example native_glass` on an isolated macOS desktop.
Show the glass over the stripes and check both containers redraw correctly when
you type and increment. Tab between the controls, test marked text with a macOS IME, and
turn on VoiceOver to check that each control is announced once. Hide and reopen the glass
repeatedly, resize, enter and leave fullscreen, and move the window between displays of
different backing scale. Inspect the hierarchy for one window and two glass wrappers while
shown, and zero wrappers after closing the panels. Repeat on macOS 14.4–25 to check the
visual-effect fallback. Compare device allocation, memory and idle frame counts with both
panels hidden, both visible at rest, and after repeated open/close cycles using the existing
performance diagnostics. The project owner confirmed refraction, text and button input on
the original prototype. Repeat those checks on this revision to validate the new frame order.

### Glass above a web page

Ordinary `cx.native_glass` rejects a panel that intersects a page surface. A topmost
Omnibox or Downloads panel can use `cx.native_glass_overlay`: the page layer stays below
the main Metal layer, and the hosted AppKit view sits above both. When the kit draws a
higher overlay (such as a menu or prompt), keep the panel in the parent pass so the higher
overlay stays visible. Glass off and Reduce Transparency also use the themed parent pass.
This does not change inline address editing or allow a surface inside the captured subtree.

Check on a physical Mac before shipping:

- On macOS 26 or newer, scroll a contrasting live page behind both panels with Glass on.
  Check refraction over the real page and sidebar; compare with the debug fallback
  `ELARIS_REMOTE_LAYERS=0`. Verify the embedded host, not just a system material in a test.
- Resize, switch scales, enter fullscreen and repeatedly open, dismiss and hide the window.
  Check corners, caret, result clipping, stale frames and removal of each host.
- Check marked text, keyboard navigation, VoiceOver, outside clicks, Escape, and a menu
  or permission prompt above the panel. No duplicate input, leaked clicks or hidden prompts.
- Toggle Glass, Reduce Transparency and Reduce Motion. Check the older macOS visual-effect
  fallback separately. Headless tests cannot certify native sampling or animation smoothness.

## Native controls and layout boundary

The control API is `cx.native_view(key, NativeButton::new(title).fallback(elaris_content))`.
The returned element participates in ordinary Elaris layout and uses `.on_press(...)` or
`.on_native_value_change(...)`. On macOS, the per-window `platform::macos::embedded::Hosts`
registry reuses AppKit controls, updates changed properties and committed geometry, and queues
actions through the owning runtime. Explicit width and height override fallback intrinsic sizing.
Unsupported platforms and unmounted native hosts keep the Elaris fallback visible and accessible;
a mounted native view replaces its fallback in paint and accessibility trees.

Reusable controls are `NativeButton`, `NativeSwitch`, `NativeSlider`, and
`NativeSegmentedControl`. Buttons support text, SF Symbols, `with_symbol`, tooltips, accessibility
labels, control sizes, explicit dimensions, tint, and the standard, glass, and toggle styles. The
public AppKit SDK exposes one glass button bezel, not a distinct prominent glass style. The glass
bezel is selected when macOS 26 AppKit support is available. An unavailable SF Symbol leaves the
Elaris fallback visible.

Switches, sliders, and segmented controls report `NativeValue::Boolean`, `NativeValue::Number`,
and `NativeValue::Selection` through `.on_native_value_change(...)`. Events use the existing
runtime action queue. Pending continuous values coalesce by host, programmatic updates do not send
AppKit actions, and callbacks from replaced native hosts are discarded. Supply `.fallback(...)`
content to preserve interaction when native hosting is unavailable.

Native children sit above the window's single GPU surface. Adjacent native controls and Elaris
siblings work, while arbitrary interleaving and GPU content above a native view are not supported.
Native controls hide when transparent, fully clipped, or only partly within an inherited rectangular
clip; the Elaris fallback retains normal clipping. Rounded clipping of native descendants is not
supported. The native button owns AppKit hit testing and control behavior; Elaris owns its action
handler and layout. The host detaches targets and removes views when their keyed element leaves the
committed tree. Geometry is synchronized during normal runtime preparation, including animated
layout commits, without a separate polling timer.

Run the controls showcase with `cargo run --locked -p elaris-ui --example native_controls`. It
demonstrates native controls over GPU-rendered colour, mixed Elaris controls, shared state,
animated movement, and conditional insertion/removal. Native visual validation requires macOS and
should use a separate or offscreen test desktop.

## Validation checklist

Use a separate test profile and a hidden/offscreen desktop for native visual checks. Do not launch
test windows on the user's active desktop. Verify actual window and view hierarchy, native glass
sampling over both browser chrome and web content, pointer and keyboard routing, focus restoration,
resize/fullscreen behavior, appearance and reduced motion, repeated show/dismiss cycles, and that
an embedded surface creates no additional `NSWindow`. Headless unit tests can validate coordinate
conversion and host state decisions, but cannot establish native backdrop composition.
