//! Whether Windows lets Stalker hear the microphone.
//!
//! The switches are those of the person, in Configuración, so all that can be done here is to say which one is off.

use super::code::MICROPHONE_BLOCKED;
use crate::com::{self, failed};
use crate::{Error, code};
use windows::Security::Authorization::AppCapabilityAccess::{
    AppCapability, AppCapabilityAccessStatus,
};
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::core::HSTRING;

/// Opens the page of Configuración with the switches of the microphone.
pub const PRIVACY_SETTINGS: &str = "ms-settings:privacy-microphone";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MicrophoneAccess {
    Allowed,
    /// The person, or whoever manages the computer, turned it off.
    Blocked,
    /// Windows did not decide yet, or does not say it for a program that is not packaged. Opening the microphone
    /// is what tells: it fails with [`MICROPHONE_BLOCKED`].
    Unknown,
}

/// What Windows says now, without opening anything or showing a dialog.
pub fn microphone_access() -> MicrophoneAccess {
    if com::join_apartment().is_err() {
        return MicrophoneAccess::Unknown;
    }
    AppCapability::Create(&HSTRING::from("microphone"))
        .and_then(|capability| capability.CheckAccess())
        .map_or(MicrophoneAccess::Unknown, access)
}

fn access(status: AppCapabilityAccessStatus) -> MicrophoneAccess {
    match status {
        AppCapabilityAccessStatus::Allowed => MicrophoneAccess::Allowed,
        AppCapabilityAccessStatus::DeniedByUser | AppCapabilityAccessStatus::DeniedBySystem => {
            MicrophoneAccess::Blocked
        }
        _ => MicrophoneAccess::Unknown,
    }
}

/// The error of a microphone that Windows blocks.
pub fn blocked() -> Error {
    Error::new(
        MICROPHONE_BLOCKED,
        "Windows no deja que Stalker use el micrófono. Actívalo en Configuración → Privacidad y seguridad → \
         Micrófono: el acceso al micrófono, el de las aplicaciones y el de las aplicaciones de escritorio.",
    )
}

/// The error of a microphone that did not open: blocked, or anything else.
pub(super) fn microphone_error(what: &str, error: &windows::core::Error) -> Error {
    if error.code() == E_ACCESSDENIED {
        blocked()
    } else {
        failed(code::CAPTURE, what, error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Media::Audio::AUDCLNT_E_DEVICE_IN_USE;

    #[test]
    fn a_blocked_microphone_is_not_like_any_other_failure() {
        let error =
            |code| microphone_error("No se pudo", &windows::core::Error::from_hresult(code));
        let denied = error(E_ACCESSDENIED);
        assert_eq!(denied.code, MICROPHONE_BLOCKED);
        assert!(denied.message.contains("Privacidad y seguridad"));
        assert_eq!(error(AUDCLNT_E_DEVICE_IN_USE).code, code::CAPTURE);
    }

    #[test]
    fn only_a_refusal_counts_as_blocked() {
        use AppCapabilityAccessStatus as Status;
        assert_eq!(access(Status::Allowed), MicrophoneAccess::Allowed);
        assert_eq!(access(Status::DeniedByUser), MicrophoneAccess::Blocked);
        assert_eq!(access(Status::DeniedBySystem), MicrophoneAccess::Blocked);
        assert_eq!(access(Status::NotDeclaredByApp), MicrophoneAccess::Unknown);
        assert_eq!(
            access(Status::UserPromptRequired),
            MicrophoneAccess::Unknown
        );
    }
}
