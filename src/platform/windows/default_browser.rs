// SPDX-License-Identifier: GPL-3.0-only

//! Default web browser on Windows. Windows lists only browsers an installer registered under
//! `RegisteredApplications`, and lets only the person choose among them, in Settings.

pub(crate) fn is_default() -> Option<bool> {
    None
}

pub(crate) fn make_default() -> Result<(), String> {
    Err("Choose the default browser in Windows Settings, under Apps > Default apps.".to_owned())
}
