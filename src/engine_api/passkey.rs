//! The steps of a WebAuthn ceremony that the engine asks the browser to show: which passkey or
//! authenticator to use, the touch of a security key (with a QR code for a phone), a PIN, a
//! message, or that the ceremony succeeded.

use serde::Deserialize;

/// What the engine shows the user for a site's passkey ceremony, and where it is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyPrompt {
    /// Names the step: an update to it has the same id, and the next step has another.
    pub request_id: u64,
    /// The site the ceremony is for.
    pub rp_id: String,
    pub step: PasskeyStep,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum PasskeyStep {
    /// Which passkey or authenticator to use. No options means the browser has no passkey for the
    /// site, which the user is told.
    Choice {
        choice: ChoiceKind,
        options: Vec<String>,
    },
    /// Connect and touch a security key. With a QR code, a phone can answer instead.
    SecurityKey {
        action: SecurityKeyAction,
        qr_code: Option<QrCode>,
        /// How far the ceremony is with a phone, when there is a QR code.
        phone: Option<PhoneState>,
    },
    /// A PIN of a security key or of the passkeys the browser keeps, at least `shortest` characters.
    Pin { reason: PinReason, shortest: usize },
    /// Why the ceremony cannot go on. The user reads it and closes it.
    Message { message: PasskeyMessage },
    /// The ceremony gave the site its credential. It ends the step it has the id of, and nothing
    /// answers it.
    Succeeded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChoiceKind {
    /// The accounts of the passkeys to sign in with.
    Account,
    /// The same, with a security key as the last option.
    AccountOrSecurityKey,
    /// The same, for a form control the user is in and can go on typing in.
    AccountForFormControl,
    /// The authenticators to create a passkey on.
    Authenticator,
    /// How to go on after the platform did not verify the user.
    OtherWaysToSignIn,
    OtherWaysToCreate,
    /// How to go on after the platform did not give the passkeys it has.
    PasskeysNotRead,
}

impl ChoiceKind {
    #[must_use]
    pub fn creates_passkey(self) -> bool {
        matches!(self, Self::Authenticator | Self::OtherWaysToCreate)
    }

    /// The options are ways to go on after a failure, not accounts.
    #[must_use]
    pub fn is_other_ways(self) -> bool {
        matches!(
            self,
            Self::OtherWaysToSignIn | Self::OtherWaysToCreate | Self::PasskeysNotRead
        )
    }

    /// The last option is a security key rather than an account.
    #[must_use]
    pub fn ends_with_security_key(self) -> bool {
        self == Self::AccountOrSecurityKey
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecurityKeyAction {
    SignIn,
    CreatePasskey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhoneState {
    /// The user can scan the QR code.
    ShowsQrCode,
    BluetoothIsOff,
    BluetoothIsNotAllowed,
    NoBluetooth,
    /// A phone scanned the code and the browser connects to it.
    Connecting,
    /// The phone has the request, and its user goes on there.
    WaitingForUser,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinReason {
    SecurityKeyRequired,
    SecurityKeyWrong,
    /// A new PIN for the passkeys the browser keeps, typed twice.
    NewBrowserPin,
    BrowserPinRequired,
    BrowserPinWrong,
}

impl PinReason {
    #[must_use]
    pub fn is_security_key(self) -> bool {
        matches!(self, Self::SecurityKeyRequired | Self::SecurityKeyWrong)
    }

    #[must_use]
    pub fn is_new(self) -> bool {
        self == Self::NewBrowserPin
    }

    /// The user already gave a PIN that was not accepted.
    #[must_use]
    pub fn is_retry(self) -> bool {
        matches!(self, Self::SecurityKeyWrong | Self::BrowserPinWrong)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PasskeyMessage {
    SecurityKeyHasNoPasskey,
    SecurityKeyAlreadyHasPasskey,
    SecurityKeyPinBlocked,
    SecurityKeyNotSupported,
    PhoneHasNoPasskey,
    PhoneAlreadyHasPasskey,
    PhoneNotSupported,
}

/// A QR code for a phone to scan: `modules` has a `1` for each dark module of the `size` by `size`
/// square and a `0` for each light one, row by row.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct QrCode {
    pub size: usize,
    modules: String,
}

impl QrCode {
    pub(crate) fn is_square(&self) -> bool {
        self.size.checked_mul(self.size) == Some(self.modules.len())
            && self
                .modules
                .bytes()
                .all(|module| matches!(module, b'0' | b'1'))
    }

    /// Whether the module in this column and row is dark.
    #[must_use]
    pub fn is_dark(&self, column: usize, row: usize) -> bool {
        column < self.size
            && row < self.size
            && self.modules.as_bytes()[row * self.size + column] == b'1'
    }
}

/// How the user answers a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasskeyAnswer {
    /// The option at this index of a choice.
    Choose(usize),
    /// The PIN the user typed.
    Pin(String),
    /// The user cancelled or closed the step.
    Cancel,
}
