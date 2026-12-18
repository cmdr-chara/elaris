// SPDX-License-Identifier: GPL-3.0-only

use std::cell::RefCell;
use std::rc::Rc;

use adblock::{Engine, request::Request};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    DOMContentLoadedEventHandler, ExecuteScriptCompletedHandler, NavigationStartingEventHandler,
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::core::{HSTRING, Interface, PWSTR, Result, w};

use super::Rules;

pub(in super::super) fn listen(
    web: &ICoreWebView2,
    environment: &ICoreWebView2Environment10,
    rules: Rules,
) -> Result<()> {
    let env = environment.clone();
    let network = rules.clone();
    let mut token = 0;
    // SAFETY: registration and callbacks run on the controller's STA. The controller
    // releases the handlers on close. Callbacks use the sender instead of retaining it.
    unsafe {
        if let Ok(current) = web.cast::<ICoreWebView2_22>() {
            current.AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
        } else {
            web.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        }
        // Main and frame requests both report DOCUMENT without Sec-Fetch-Dest.
        // Track the top-level target (including redirects) and block the frame's
        // actual request: cancelling FrameNavigationStarting alone can still send it.
        let main = Rc::new(RefCell::new(String::new()));
        let navigating = main.clone();
        web.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    navigating.replace(take_pwstr(uri));
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
                let (Some(web), Some(args)) = (sender, args) else {
                    return Ok(());
                };
                let active = network.borrow();
                if let Some(engine) = active.as_ref()
                    && blocked(engine, &web, &args, &main.borrow())?
                {
                    let response = env.CreateWebResourceResponse(
                        None,
                        403,
                        w!("Blocked by Elaris"),
                        w!("Cache-Control: no-store"),
                    )?;
                    args.SetResponse(&response)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
            &DOMContentLoadedEventHandler::create(Box::new(move |sender, _| {
                if let Some(web) = sender
                    && rules.borrow().is_some()
                {
                    hide_ads(web, rules.clone())?;
                }
                Ok(())
            })),
            &mut token,
        )
    }
}

fn source(web: &ICoreWebView2) -> Result<String> {
    let mut url = PWSTR::null();
    // SAFETY: the getter transfers one allocated string to the caller.
    unsafe { web.Source(&mut url)? };
    Ok(take_pwstr(url))
}

fn blocked(
    engine: &Engine,
    web: &ICoreWebView2,
    args: &ICoreWebView2WebResourceRequestedEventArgs,
    main: &str,
) -> Result<bool> {
    let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
    let mut text = PWSTR::null();
    // SAFETY: all getters are on the owning STA. Each successful string getter
    // transfers a fresh COM allocation to take_pwstr.
    unsafe {
        args.ResourceContext(&mut context)?;
        let request = args.Request()?;
        request.Uri(&mut text)?;
        let url = take_pwstr(text);
        let kind = match context {
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => {
                if main.is_empty() || main.split('#').next() == url.split('#').next() {
                    return Ok(false);
                }
                "subdocument"
            }
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA
            | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_TEXT_TRACK => "media",
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH
            | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
            | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_EVENT_SOURCE => "xhr",
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT => "csp_report",
            _ => "other",
        };
        request.Method(&mut text)?;
        let method = take_pwstr(text);
        Ok(matches_request(engine, &url, &source(web)?, kind, &method))
    }
}

fn matches_request(engine: &Engine, url: &str, site: &str, kind: &str, method: &str) -> bool {
    Request::new(url, site, kind, method)
        .is_ok_and(|request| engine.check_network_request(&request).should_block())
}

// Generic cosmetic rules are indexed by class and ID. Only query names present on
// this document, and cap the amount of page data crossing the COM boundary.
const ELEMENTS: &str = r#"(() => {
    const classes = new Set(), ids = new Set();
    for (const node of document.querySelectorAll('[class],[id]')) {
        if (node.id && node.id.length < 256) ids.add(node.id);
        for (const name of node.classList) {
            if (name.length < 256) classes.add(name);
            if (classes.size + ids.size >= 4096) break;
        }
        if (classes.size + ids.size >= 4096) break;
    }
    return [Array.from(classes), Array.from(ids)];
})()"#;

fn hide_ads(web: ICoreWebView2, rules: Rules) -> Result<()> {
    let site = source(&web)?;
    if !site.starts_with("https://") && !site.starts_with("http://") {
        return Ok(());
    }
    let target = web.clone();
    let done = ExecuteScriptCompletedHandler::create(Box::new(move |status, json| {
        let active = rules.borrow();
        let Some(engine) = active.as_ref() else {
            return Ok(());
        };
        if status.is_err() || source(&target)? != site {
            return Ok(());
        }
        let mut resources = engine.url_cosmetic_resources(&site);
        if !resources.generichide
            && let Ok((classes, ids)) = serde_json::from_str::<(Vec<String>, Vec<String>)>(&json)
        {
            resources
                .hide_selectors
                .extend(engine.hidden_class_id_selectors(classes, ids, &resources.exceptions));
        }
        if resources.hide_selectors.is_empty() {
            return Ok(());
        }
        // Treat selectors as data. CSSStyleSheet parses one rule at a time so an
        // unsupported selector cannot invalidate all the others.
        let selectors = serde_json::to_string(&resources.hide_selectors).unwrap();
        let url = serde_json::to_string(&site).unwrap();
        let script = format!(
            r#"(() => {{
            if (location.href !== {url}) return;
            const sheet = new CSSStyleSheet();
            for (const selector of {selectors}) {{
                if (/[{{}}@]/.test(selector)) continue;
                try {{ sheet.insertRule(selector + ' {{display:none!important}}'); }} catch {{}}
            }}
            document.adoptedStyleSheets.push(sheet);
        }})()"#
        );
        // SAFETY: this completion runs on the STA and ExecuteScript copies its input.
        unsafe { target.ExecuteScript(&HSTRING::from(script), None) }
    }));
    // SAFETY: WebView2 retains the completion callback until it returns the JSON result.
    unsafe { web.ExecuteScript(&HSTRING::from(ELEMENTS), &done) }
}
