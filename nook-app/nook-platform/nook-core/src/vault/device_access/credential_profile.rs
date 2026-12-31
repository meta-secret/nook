//! Recorded credential metadata is owned by the credential that produced it.

use super::{DeviceAccessProfileV1, PasskeyAccessProfile};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum DeviceCredentialProfile {
    #[default]
    Unrecorded,
    Passkey(PasskeyAccessProfile),
}
impl DeviceCredentialProfile {
    pub(super) fn is_unrecorded(&self) -> bool {
        matches!(self, Self::Unrecorded)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("passkey credential metadata is not recorded")]
pub struct PasskeyMetadataUnrecorded;

impl<'a> TryFrom<&'a DeviceAccessProfileV1> for &'a PasskeyAccessProfile {
    type Error = PasskeyMetadataUnrecorded;

    fn try_from(profile: &'a DeviceAccessProfileV1) -> Result<Self, Self::Error> {
        match &profile.credential {
            DeviceCredentialProfile::Unrecorded => Err(PasskeyMetadataUnrecorded),
            DeviceCredentialProfile::Passkey(passkey) => Ok(passkey),
        }
    }
}

impl<'a> TryFrom<&'a mut DeviceAccessProfileV1> for &'a mut PasskeyAccessProfile {
    type Error = PasskeyMetadataUnrecorded;

    fn try_from(profile: &'a mut DeviceAccessProfileV1) -> Result<Self, Self::Error> {
        match &mut profile.credential {
            DeviceCredentialProfile::Unrecorded => Err(PasskeyMetadataUnrecorded),
            DeviceCredentialProfile::Passkey(passkey) => Ok(passkey),
        }
    }
}

impl TryFrom<DeviceAccessProfileV1> for PasskeyAccessProfile {
    type Error = PasskeyMetadataUnrecorded;

    fn try_from(profile: DeviceAccessProfileV1) -> Result<Self, Self::Error> {
        match profile.credential {
            DeviceCredentialProfile::Unrecorded => Err(PasskeyMetadataUnrecorded),
            DeviceCredentialProfile::Passkey(passkey) => Ok(passkey),
        }
    }
}
