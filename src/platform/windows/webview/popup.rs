// SPDX-License-Identifier: GPL-3.0-only

//! Keep WebView2's new-window request on its STA while Elaris allocates a tab.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Deferral, ICoreWebView2NewWindowRequestedEventArgs,
};
use webview2_com::{NewWindowRequestedEventHandler, WindowCloseRequestedEventHandler, take_pwstr};
use windows::core::{BOOL, PWSTR, Result};

use crate::engine::Update;
use crate::tab::TabId;

pub(super) type Requests = Rc<RefCell<HashMap<u64, Popup>>>;

pub(super) struct Popup {
    args: ICoreWebView2NewWindowRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}

impl Popup {
    pub(super) fn adopt(&self, web: &ICoreWebView2) -> Result<()> {
        // SAFETY: the target is a fresh, unnavigated controller from the opener's
        // environment and profile. WebView2 performs the original navigation.
        unsafe { self.args.SetNewWindow(web) }
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: ownership moves from opener to target on this STA. Complete
        // exactly once, including cancellation or controller creation failure.
        let _ = unsafe { self.deferral.Complete() };
    }
}

pub(super) fn listen(
    web: &ICoreWebView2,
    id: TabId,
    send: impl Fn(Update) + Clone + 'static,
) -> Result<Requests> {
    static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);
    let requests = Requests::default();
    let pending = requests.clone();
    let opened = send.clone();
    let mut token = 0;
    // SAFETY: handlers run on the controller's STA and take ownership of Uri.
    unsafe {
        web.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                args.SetHandled(true)?;
                let mut user = BOOL::default();
                args.IsUserInitiated(&mut user)?;
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                let url = take_pwstr(uri);
                if user.as_bool()
                    && (url.starts_with("https://")
                        || url.starts_with("http://")
                        || url == "about:blank")
                {
                    let request = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
                    let deferral = args.GetDeferral()?;
                    pending
                        .borrow_mut()
                        .insert(request, Popup { args, deferral });
                    opened(Update::Popup(id, request, true));
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                send(Update::PopupClosed(id));
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(requests)
}
