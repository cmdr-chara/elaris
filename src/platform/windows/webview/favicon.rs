// SPDX-License-Identifier: GPL-3.0-only

//! Use WebView2's site icons for the tab strip, sidebar and favourites.
use std::cell::Cell;
use std::rc::Rc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, ICoreWebView2, ICoreWebView2_15,
};
use webview2_com::{FaviconChangedEventHandler, GetFaviconCompletedHandler};
use windows::Win32::System::Com::IStream;
use windows::core::Interface;

use crate::engine::TabUpdate;
use elaris::engine_api::Favicon;

pub(super) fn listen(web: &ICoreWebView2, send: impl Fn(TabUpdate) + Clone + 'static) {
    let Ok(web) = web.cast::<ICoreWebView2_15>() else {
        return;
    };
    // A navigation can clear the icon, then publish another before the first read completes.
    let latest = Rc::new(Cell::new(0_u64));
    let changed = FaviconChangedEventHandler::create(Box::new(move |sender, _| {
        let Some(sender) = sender else { return Ok(()) };
        let request = latest.get().wrapping_add(1);
        latest.set(request);
        let current = latest.clone();
        let update = send.clone();
        let completed = GetFaviconCompletedHandler::create(Box::new(move |status, stream| {
            if current.get() == request {
                let icon = status.ok().and(stream).and_then(read_icon);
                update(TabUpdate::Favicon(icon));
            }
            Ok(())
        }));
        let sender = sender.cast::<ICoreWebView2_15>()?;
        // SAFETY: both callbacks run on the controller's STA. WebView2 retains the handler.
        if unsafe { sender.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &completed) }.is_err()
        {
            send(TabUpdate::Favicon(None));
        }
        Ok(())
    }));
    // SAFETY: the controller owns this registration until Close. Icons are optional.
    let _ = unsafe { web.add_FaviconChanged(&changed, &mut 0) };
}

fn read_icon(stream: IStream) -> Option<Favicon> {
    const MAX_BYTES: u32 = 256 * 1024;
    let mut bytes = vec![0; MAX_BYTES as usize];
    let mut read = 0;
    // SAFETY: the destination holds MAX_BYTES and the byte count lives through the call.
    unsafe { stream.Read(bytes.as_mut_ptr().cast(), MAX_BYTES, Some(&mut read)) }
        .ok()
        .ok()?;
    let bytes = bytes.get(..read as usize)?;
    let (width, height, rgba) = elaris_ui::image::png_rgba_bytes(bytes)?;
    Some(Favicon {
        width,
        height,
        rgba,
    })
}
