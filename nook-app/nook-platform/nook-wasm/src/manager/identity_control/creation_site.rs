//! Browser evidence collected only when signing a creation or registration.

use super::super::session::DeviceSessionState;
use crate::{BrowserPasskeyObservation, NookError};
use nook_core::{CreationOrigin, IdentityCreationEvidence, SigningIdentity};

pub(super) struct SiteObservation<'a> {
    pub(super) device: &'a DeviceSessionState,
    pub(super) signer: &'a SigningIdentity,
}

pub(super) enum CreationSite<'a> {
    Unavailable,
    Website(IdentityCreationEvidence<'a>),
}

impl<'a> SiteObservation<'a> {
    pub(super) fn observe(self) -> Result<CreationSite<'a>, NookError> {
        let Some(window) = web_sys::window() else {
            return Ok(CreationSite::Unavailable);
        };
        let location = window.location();
        match location.protocol().as_deref() {
            Ok("https:" | "http:") => {}
            // In particular, never publish extension IDs.
            Ok(_) => return Ok(CreationSite::Unavailable),
            Err(_) => return Err(NookError::invariant("Unavailable creation protocol")),
        }
        let origin = location
            .origin()
            .map_err(|_| NookError::invariant("Unavailable creation origin"))?;
        Ok(CreationSite::Website(IdentityCreationEvidence {
            origin: CreationOrigin::try_from(origin)?,
            rp_id: self.device.ceremony_rp.clone(),
            platform: BrowserPasskeyObservation::client_environment().platform,
            signer: self.signer,
        }))
    }
}
