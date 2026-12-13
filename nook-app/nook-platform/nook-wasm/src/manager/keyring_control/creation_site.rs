//! Browser evidence collected only when signing a creation or registration.

use super::super::session::DeviceSessionState;
use crate::BrowserPasskeyObservation;
use crate::passkey_browser::WebProtocol;
use nook_core::{CreationOrigin, KeyringCreationEvidence, SigningIdentity};

pub(super) struct SiteObservation<'a> {
    pub(super) device: &'a DeviceSessionState,
    pub(super) signer: &'a SigningIdentity,
}

pub(super) enum CreationSite<'a> {
    Unavailable,
    Website(KeyringCreationEvidence<'a>),
}

impl<'a> SiteObservation<'a> {
    pub(super) fn observe(self) -> CreationSite<'a> {
        let Some(window) = web_sys::window() else {
            return CreationSite::Unavailable;
        };
        // The origin carries no page data. In particular, skip extension IDs.
        let location = window.location();
        let Ok(protocol) = location.protocol() else {
            return CreationSite::Unavailable;
        };
        let Ok(_) = protocol.parse::<WebProtocol>() else {
            return CreationSite::Unavailable;
        };
        let Ok(raw) = location.origin() else {
            return CreationSite::Unavailable;
        };
        let Ok(origin) = CreationOrigin::try_from(raw) else {
            return CreationSite::Unavailable;
        };
        CreationSite::Website(KeyringCreationEvidence {
            origin,
            rp_id: self.device.ceremony_rp.clone(),
            platform: BrowserPasskeyObservation::client_environment().platform,
            signer: self.signer,
        })
    }
}
