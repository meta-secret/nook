//! Public site evidence and the separately sealed creator platform. These
//! observations do not participate in membership, key selection or recovery.

use nook_event_log::{MemberSealedPlatform, ProvenanceSigning};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use zeroize::Zeroizing;

use crate::{
    AppKey, CreationOrigin, CreationRpId, EventError, IdentityControlOperation,
    IdentityControlState, IdentityEvent, IdentityMemberKeys, IdentityProvenance,
    PasskeyObservedPlatform, SigningIdentity, VaultResult,
};

pub struct IdentityCreationEvidence<'a> {
    pub origin: CreationOrigin,
    pub rp_id: CreationRpId,
    pub platform: PasskeyObservedPlatform,
    pub signer: &'a SigningIdentity,
}

pub struct VaultRegistrationEvidence<'a> {
    pub event: IdentityEvent,
    pub state: &'a IdentityControlState,
}

impl IdentityCreationEvidence<'_> {
    /// The founder is the only app at genesis.
    pub fn record(self, genesis: IdentityEvent) -> VaultResult<IdentityEvent> {
        let [IdentityControlOperation::IdentityCreated { founder }] =
            genesis.body.operations.as_slice()
        else {
            return Err(
                EventError::IdentityControlInvalid("expected identity genesis".to_owned()).into(),
            );
        };
        let recipient = self.seal_for(founder)?;
        Ok(genesis.with_provenance(ProvenanceSigning {
            origin: self.origin,
            rp_id: self.rp_id,
            recipients: vec![recipient],
            signer: self.signer,
        })?)
    }

    /// Seal only to active app members at registration, never recovery keys.
    pub fn register(self, request: VaultRegistrationEvidence<'_>) -> VaultResult<IdentityEvent> {
        let VaultRegistrationEvidence { event, state } = request;
        match &event.body.identity_id {
            id if id == &state.identity_id => {}
            _ => {
                return Err(EventError::IdentityControlInvalid(
                    "registration belongs to another keyring".to_owned(),
                )
                .into());
            }
        }
        let recipients = state
            .app_members()
            .map(|(member, _)| self.seal_for(&member.keys))
            .collect::<VaultResult<Vec<_>>>()?;
        Ok(event.with_provenance(ProvenanceSigning {
            origin: self.origin,
            rp_id: self.rp_id,
            recipients,
            signer: self.signer,
        })?)
    }

    fn seal_for(&self, member: &IdentityMemberKeys) -> VaultResult<MemberSealedPlatform> {
        // Pad the small JSON value so its encrypted length cannot distinguish
        // an Android device from a Mac, for example.
        let mut bytes =
            Zeroizing::new(serde_json::to_vec(&self.platform).map_err(EventError::from)?);
        bytes.resize(32, b' ');
        Ok(MemberSealedPlatform {
            app_id: member.app_id.clone(),
            ciphertext: member.encryption_public_key.seal_bytes(&bytes)?,
        })
    }
}

pub struct CreatorDeviceRequest<'a> {
    pub provenance: &'a IdentityProvenance,
    pub app_key: &'a AppKey,
}

/// Unavailable for historical events and for apps added after the event.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state")]
pub enum CreatorDevice {
    Unavailable,
    Observed {
        #[tsify(
            type = "'unknown' | 'android' | 'apple-mobile' | 'mac-os' | 'windows' | 'linux' | 'other'"
        )]
        platform: PasskeyObservedPlatform,
    },
}

impl CreatorDevice {
    pub fn open(request: CreatorDeviceRequest<'_>) -> VaultResult<Self> {
        let CreatorDeviceRequest {
            provenance,
            app_key,
        } = request;
        let IdentityProvenance::Recorded { recipients, .. } = provenance else {
            return Ok(Self::Unavailable);
        };
        let Some(sealed) = recipients
            .iter()
            .find(|sealed| &sealed.app_id == app_key.app_id())
        else {
            return Ok(Self::Unavailable);
        };
        let plaintext = Zeroizing::new(app_key.open_utf8(&sealed.ciphertext)?);
        match serde_json::from_str(&plaintext) {
            Ok(PasskeyObservedPlatform::Unknown) => Ok(Self::Unavailable),
            Ok(platform) => Ok(Self::Observed { platform }),
            Err(_) => Err(EventError::IdentityControlInvalid(
                "invalid sealed creator platform".to_owned(),
            )
            .into()),
        }
    }
}
