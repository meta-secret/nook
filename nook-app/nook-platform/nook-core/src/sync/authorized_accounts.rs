//! Accounts authorized to reach a shared sync-provider target.
//!
//! Google Drive and iCloud providers are always shared. Their access list is
//! the provider's own sharing state — the vault folder's Drive permissions or
//! the `CloudKit` share's participants — so Nook keeps no second copy of it.
//! Adding a device names one account from this list; the new device signs in
//! with that account and the provider grants access, never an invite secret.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::errors::{ValidationError, ValidationResult};
use crate::{GoogleDriveFolderId, ProtocolViolation};
use nook_auth2::{DriveEnrollmentHint, EnrollmentEmail};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use tsify::Tsify;
use url::{ParseError, Url};

/// Which part of the observed permission prevented a Drive request.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum DrivePermissionUrlError {
    #[error("Invalid Drive permissions target")]
    Target(#[source] ParseError),
    #[error("Invalid Drive permission")]
    InvalidPermission,
    #[error("Invalid Drive permission")]
    Permission(#[source] ParseError),
}

impl From<&DrivePermissionUrlError> for ProtocolViolation {
    fn from(error: &DrivePermissionUrlError) -> Self {
        match error {
            DrivePermissionUrlError::Target(_) => Self::InvalidTarget,
            DrivePermissionUrlError::InvalidPermission | DrivePermissionUrlError::Permission(_) => {
                Self::InvalidPermission
            }
        }
    }
}

/// A plausible account email, compared case-insensitively. Values crossing the
/// web boundary are validated again when they are deserialized.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(try_from = "String")]
pub struct AuthorizedAccountEmail(String);

impl TryFrom<String> for AuthorizedAccountEmail {
    type Error = ValidationError;
    fn try_from(value: String) -> ValidationResult<Self> {
        Self::try_from(value.as_str())
    }
}

impl TryFrom<&str> for AuthorizedAccountEmail {
    type Error = ValidationError;

    fn try_from(value: &str) -> ValidationResult<Self> {
        let value = value.trim();
        if value.is_empty() {
            return Err(ValidationError::SharedJoinerIdentityRequired);
        }
        EnrollmentEmail { value }.validate()?;
        Ok(Self(value.to_owned()))
    }
}

impl AuthorizedAccountEmail {
    /// A discovery hint only. Given the timestamp, a guessed email can be tested.
    pub(crate) fn drive_hint(&self, issued_at: &crate::IsoTimestamp) -> DriveEnrollmentHint {
        let Self(address) = self;
        issued_at.drive_hint(EnrollmentEmail { value: address })
    }

    pub(crate) fn check_drive_hint(
        &self,
        envelope: &crate::EnrollmentCodeEnvelope,
    ) -> nook_auth2::EnrollmentResult<()> {
        let Self(address) = self;
        envelope.check_drive_hint(EnrollmentEmail { value: address })
    }

    pub(crate) fn same_account(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&other.0)
    }

    fn display_order(&self, other: &Self) -> Ordering {
        self.0
            .bytes()
            .map(|byte| byte.to_ascii_lowercase())
            .cmp(other.0.bytes().map(|byte| byte.to_ascii_lowercase()))
    }

    #[must_use]
    pub fn matches(&self, other: &str) -> bool {
        self.0.eq_ignore_ascii_case(other.trim())
    }
}

/// What an authorized account may do with the shared target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum AuthorizedAccountRole {
    Owner,
    Writer,
    Reader,
}

/// Completed provider observations scoped to their folder. Display lists
/// decoded from the web or projected from iCloud cannot authorize writes.
pub struct DriveFolderPermissions {
    folder: GoogleDriveFolderId,
    observed: AuthorizedAccountList,
}

impl GoogleDriveFolderId {
    #[must_use]
    pub fn permissions(self, rows: Vec<DrivePermissionObservation>) -> DriveFolderPermissions {
        DriveFolderPermissions {
            folder: self,
            observed: AuthorizedAccountList::from(rows),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct AuthorizedAccountAddition {
    folder: GoogleDriveFolderId,
    email: AuthorizedAccountEmail,
}

impl AuthorizedAccountAddition {
    #[must_use]
    pub fn folder(&self) -> &GoogleDriveFolderId {
        &self.folder
    }

    #[must_use]
    pub fn email(&self) -> &AuthorizedAccountEmail {
        &self.email
    }
}

/// A provider handle may be revoked only on its observed folder after
/// excluding the owner.
#[derive(Debug, PartialEq, Eq)]
pub struct AuthorizedAccountRemoval {
    folder: GoogleDriveFolderId,
    permission: DrivePermissionId,
}

#[derive(Debug, PartialEq, Eq)]
struct DrivePermissionId(String);

impl TryFrom<&AuthorizedAccount> for DrivePermissionId {
    type Error = ValidationError;

    fn try_from(account: &AuthorizedAccount) -> ValidationResult<Self> {
        match account.role {
            AuthorizedAccountRole::Owner => Err(ValidationError::AuthorizedAccountOwner),
            AuthorizedAccountRole::Reader | AuthorizedAccountRole::Writer => {
                Ok(Self(account.access_id.clone()))
            }
        }
    }
}

impl AuthorizedAccountRemoval {
    #[must_use]
    pub fn folder(&self) -> &GoogleDriveFolderId {
        &self.folder
    }

    /// The handle is an opaque path segment of the observed folder.
    pub fn permission_url(&self) -> Result<Url, DrivePermissionUrlError> {
        self.permission.url_in(&self.folder)
    }
}

impl DrivePermissionId {
    fn url_in(&self, folder: &GoogleDriveFolderId) -> Result<Url, DrivePermissionUrlError> {
        const ESCAPE: &AsciiSet = &NON_ALPHANUMERIC
            .remove(b'-')
            .remove(b'.')
            .remove(b'_')
            .remove(b'~');
        let id = match self.0.trim() {
            "" | "." | ".." => return Err(DrivePermissionUrlError::InvalidPermission),
            id => utf8_percent_encode(id, ESCAPE),
        };
        let folder = folder.permissions_url()?;
        Url::parse(&format!("{folder}/{id}")).map_err(DrivePermissionUrlError::Permission)
    }
}

/// Whether the account has taken up its access yet. Drive permissions are
/// active at once; a `CloudKit` participant must accept the share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum AuthorizedAccountStatus {
    Active,
    Invited,
}

/// One account with access to the shared target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct AuthorizedAccount {
    pub email: AuthorizedAccountEmail,
    pub role: AuthorizedAccountRole,
    pub status: AuthorizedAccountStatus,
    /// The provider's handle for this access: the Drive permission id or the
    /// `CloudKit` participant id. It is not a credential.
    pub access_id: String,
}

/// The provider's access list in display order: the owner first, then by email.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct AuthorizedAccountList {
    pub accounts: Vec<AuthorizedAccount>,
}

impl AuthorizedAccountList {
    fn ordered(mut accounts: Vec<AuthorizedAccount>) -> Self {
        accounts.sort_by(|left, right| {
            left.role
                .cmp(&right.role)
                .then_with(|| left.email.display_order(&right.email))
        });
        accounts.dedup_by(|later, earlier| earlier.email.same_account(&later.email));
        Self { accounts }
    }

    fn listed(&self, email: &str) -> ValidationResult<&AuthorizedAccount> {
        self.accounts
            .iter()
            .find(|account| account.email.matches(email))
            .ok_or(ValidationError::AuthorizedAccountMissing)
    }

    /// An invite names the canonical email of a listed owner or writer.
    pub fn invite_account(&self, email: &str) -> ValidationResult<&AuthorizedAccountEmail> {
        let account = self.listed(email)?;
        match account.role {
            AuthorizedAccountRole::Owner | AuthorizedAccountRole::Writer => Ok(&account.email),
            AuthorizedAccountRole::Reader => Err(ValidationError::AuthorizedAccountReadOnly),
        }
    }
}

impl DriveFolderPermissions {
    #[must_use]
    pub fn accounts(&self) -> &AuthorizedAccountList {
        &self.observed
    }

    /// An existing permission cannot be added again.
    pub fn addition(self, email: &str) -> ValidationResult<AuthorizedAccountAddition> {
        let requested = AuthorizedAccountEmail::try_from(email)?;
        match self
            .observed
            .accounts
            .iter()
            .find(|account| account.email.same_account(&requested))
        {
            Some(_) => Err(ValidationError::AuthorizedAccountExists),
            None => Ok(AuthorizedAccountAddition {
                folder: self.folder,
                email: requested,
            }),
        }
    }

    /// The owner belongs to the target itself and cannot be removed.
    pub fn removal(self, email: &str) -> ValidationResult<AuthorizedAccountRemoval> {
        let permission = DrivePermissionId::try_from(self.observed.listed(email)?)?;
        Ok(AuthorizedAccountRemoval {
            folder: self.folder,
            permission,
        })
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Tsify, strum::EnumString,
)]
#[strum(serialize_all = "camelCase")]
#[serde(rename_all = "camelCase", from = "String")]
pub enum DrivePermissionType {
    User,
    Group,
    Domain,
    Anyone,
    #[default]
    Unknown,
}

impl From<String> for DrivePermissionType {
    fn from(value: String) -> Self {
        value.parse().unwrap_or(Self::Unknown)
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Tsify, strum::EnumString,
)]
#[strum(serialize_all = "camelCase")]
#[serde(rename_all = "camelCase", from = "String")]
pub enum DrivePermissionRole {
    Owner,
    Organizer,
    FileOrganizer,
    Writer,
    Commenter,
    Reader,
    #[default]
    Unknown,
}

impl From<String> for DrivePermissionRole {
    fn from(value: String) -> Self {
        value.parse().unwrap_or(Self::Unknown)
    }
}

/// One entry of a Drive `permissions.list` response.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", default)]
pub struct DrivePermissionObservation {
    pub id: String,
    #[serde(rename = "type")]
    pub permission_type: DrivePermissionType,
    pub role: DrivePermissionRole,
    pub email_address: String,
    pub deleted: bool,
}

impl TryFrom<DrivePermissionObservation> for AuthorizedAccount {
    type Error = ValidationError;

    fn try_from(observation: DrivePermissionObservation) -> Result<Self, Self::Error> {
        if observation.deleted
            || observation.permission_type != DrivePermissionType::User
            || observation.id.trim().is_empty()
        {
            return Err(ValidationError::AuthorizedAccountMissing);
        }
        let role = match observation.role {
            DrivePermissionRole::Owner | DrivePermissionRole::Organizer => {
                AuthorizedAccountRole::Owner
            }
            DrivePermissionRole::Writer | DrivePermissionRole::FileOrganizer => {
                AuthorizedAccountRole::Writer
            }
            DrivePermissionRole::Commenter | DrivePermissionRole::Reader => {
                AuthorizedAccountRole::Reader
            }
            DrivePermissionRole::Unknown => return Err(ValidationError::AuthorizedAccountMissing),
        };
        Ok(Self {
            email: AuthorizedAccountEmail::try_from(observation.email_address)?,
            role,
            status: AuthorizedAccountStatus::Active,
            access_id: observation.id.trim().to_owned(),
        })
    }
}

impl From<Vec<DrivePermissionObservation>> for AuthorizedAccountList {
    /// Individual Google accounts with access to the vault folder. Domain,
    /// group, and link permissions do not name an account a device can use.
    fn from(permissions: Vec<DrivePermissionObservation>) -> Self {
        Self::ordered(
            permissions
                .into_iter()
                .filter_map(|item| AuthorizedAccount::try_from(item).ok())
                .collect(),
        )
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Tsify, strum::EnumString,
)]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE", from = "String")]
pub enum ICloudParticipantType {
    Owner,
    Administrator,
    PrivateUser,
    PublicUser,
    #[default]
    Unknown,
}

impl From<String> for ICloudParticipantType {
    fn from(value: String) -> Self {
        value.parse().unwrap_or(Self::Unknown)
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Tsify, strum::EnumString,
)]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE", from = "String")]
pub enum ICloudParticipantPermission {
    ReadWrite,
    ReadOnly,
    #[default]
    Unknown,
}

impl From<String> for ICloudParticipantPermission {
    fn from(value: String) -> Self {
        value.parse().unwrap_or(Self::Unknown)
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Tsify, strum::EnumString,
)]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE", from = "String")]
pub enum ICloudAcceptanceStatus {
    Accepted,
    Invited,
    Pending,
    Removed,
    #[default]
    Unknown,
}

impl From<String> for ICloudAcceptanceStatus {
    fn from(value: String) -> Self {
        value.parse().unwrap_or(Self::Unknown)
    }
}

/// One participant of a `CloudKit` share as `CloudKit` JS reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", default)]
pub struct ICloudParticipantObservation {
    pub participant_id: String,
    /// `OWNER`, `ADMINISTRATOR`, `PRIVATE_USER`, or `PUBLIC_USER`.
    #[serde(rename = "type")]
    #[tsify(type = "string")]
    pub participant_type: ICloudParticipantType,
    /// `READ_WRITE` or `READ_ONLY`.
    #[tsify(type = "string")]
    pub permission: ICloudParticipantPermission,
    /// `ACCEPTED`, `INVITED`, `PENDING`, or `REMOVED`.
    #[tsify(type = "string")]
    pub acceptance_status: ICloudAcceptanceStatus,
    pub email_address: String,
}

impl TryFrom<ICloudParticipantObservation> for AuthorizedAccount {
    type Error = ValidationError;

    fn try_from(observation: ICloudParticipantObservation) -> Result<Self, Self::Error> {
        let status = match observation.acceptance_status {
            ICloudAcceptanceStatus::Accepted => AuthorizedAccountStatus::Active,
            ICloudAcceptanceStatus::Invited | ICloudAcceptanceStatus::Pending => {
                AuthorizedAccountStatus::Invited
            }
            ICloudAcceptanceStatus::Removed | ICloudAcceptanceStatus::Unknown => {
                return Err(ValidationError::AuthorizedAccountMissing);
            }
        };
        let role = match observation.participant_type {
            ICloudParticipantType::Owner => AuthorizedAccountRole::Owner,
            ICloudParticipantType::Unknown => {
                return Err(ValidationError::AuthorizedAccountMissing);
            }
            ICloudParticipantType::Administrator
            | ICloudParticipantType::PrivateUser
            | ICloudParticipantType::PublicUser => match observation.permission {
                ICloudParticipantPermission::ReadWrite => AuthorizedAccountRole::Writer,
                ICloudParticipantPermission::ReadOnly => AuthorizedAccountRole::Reader,
                ICloudParticipantPermission::Unknown => {
                    return Err(ValidationError::AuthorizedAccountMissing);
                }
            },
        };
        Ok(Self {
            email: AuthorizedAccountEmail::try_from(observation.email_address)?,
            role,
            status,
            access_id: observation.participant_id.trim().to_owned(),
        })
    }
}

/// The participants a fetched `CloudKit` share reports.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct ICloudShareObservation {
    pub participants: Vec<ICloudParticipantObservation>,
}

impl From<Vec<ICloudParticipantObservation>> for AuthorizedAccountList {
    /// iCloud accounts the share names by email. A participant `CloudKit`
    /// reports without an email cannot be picked for a device invite.
    fn from(participants: Vec<ICloudParticipantObservation>) -> Self {
        Self::ordered(
            participants
                .into_iter()
                .filter_map(|item| AuthorizedAccount::try_from(item).ok())
                .collect(),
        )
    }
}

/// The joining device must sign in with the account its invite names, or it
/// would sync under an account the owner never authorized.
pub struct JoinerAccountCheck<'a> {
    pub invited: &'a str,
    pub signed_in: &'a str,
}

impl JoinerAccountCheck<'_> {
    pub fn verify(self) -> ValidationResult<()> {
        let invited = AuthorizedAccountEmail::try_from(self.invited)?;
        if invited.matches(self.signed_in) {
            Ok(())
        } else {
            Err(ValidationError::JoinerAccountMismatch)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DrivePermissionRole::{Owner, Reader, Writer};
    use DrivePermissionType::{Anyone, Domain, User};
    use ICloudAcceptanceStatus::{Accepted, Invited, Removed};
    use ICloudParticipantPermission::{ReadOnly, ReadWrite};
    use ICloudParticipantType::PrivateUser;

    fn drive(
        id: &str,
        permission_type: DrivePermissionType,
        role: DrivePermissionRole,
        email: &str,
    ) -> DrivePermissionObservation {
        DrivePermissionObservation {
            id: id.to_owned(),
            permission_type,
            role,
            email_address: email.to_owned(),
            deleted: false,
        }
    }

    fn participant(
        participant_type: ICloudParticipantType,
        permission: ICloudParticipantPermission,
        acceptance_status: ICloudAcceptanceStatus,
        email: &str,
    ) -> ICloudParticipantObservation {
        ICloudParticipantObservation {
            participant_id: format!("p-{email}"),
            participant_type,
            permission,
            acceptance_status,
            email_address: email.to_owned(),
        }
    }

    fn emails(list: &AuthorizedAccountList) -> Vec<&AuthorizedAccountEmail> {
        list.accounts.iter().map(|account| &account.email).collect()
    }

    #[test]
    fn external_roles_are_scalar_and_unknown_permissions_do_not_grant_access() -> anyhow::Result<()>
    {
        let permission: DrivePermissionObservation = serde_json::from_value(serde_json::json!({
            "type": "user", "role": "fileOrganizer", "id": "p", "emailAddress": "a@example.com"
        }))?;
        assert_eq!(permission.role, DrivePermissionRole::FileOrganizer);
        assert_eq!(
            AuthorizedAccount::try_from(permission)?.role,
            AuthorizedAccountRole::Writer
        );
        let unknown: DrivePermissionObservation = serde_json::from_value(serde_json::json!({
            "type": "user", "role": "future", "id": "p", "emailAddress": "a@example.com"
        }))?;
        assert!(AuthorizedAccount::try_from(unknown).is_err());
        for invalid in [serde_json::json!({"owner": null}), serde_json::json!(0)] {
            assert!(serde_json::from_value::<DrivePermissionRole>(invalid).is_err());
        }
        Ok(())
    }

    #[test]
    fn cloudkit_unknown_participants_cannot_inherit_write_permission() -> anyhow::Result<()> {
        let member = participant(PrivateUser, ReadWrite, Accepted, "member@example.com");
        let wire = serde_json::to_value(&member)?;
        assert_eq!(wire.get("type"), Some(&serde_json::json!("PRIVATE_USER")));
        assert_eq!(
            wire.get("permission"),
            Some(&serde_json::json!("READ_WRITE"))
        );
        assert_eq!(
            wire.get("acceptanceStatus"),
            Some(&serde_json::json!("ACCEPTED"))
        );
        for key in ["type", "permission", "acceptanceStatus"] {
            let mut unsupported = wire.clone();
            *unsupported
                .get_mut(key)
                .ok_or_else(|| anyhow::anyhow!("missing participant field"))? =
                serde_json::json!("FUTURE");
            let observed: ICloudParticipantObservation = serde_json::from_value(unsupported)?;
            assert!(AuthorizedAccount::try_from(observed).is_err());
        }
        let pending = participant(
            PrivateUser,
            ReadWrite,
            ICloudAcceptanceStatus::Pending,
            "member@example.com",
        );
        assert_eq!(
            AuthorizedAccount::try_from(pending)?.status,
            AuthorizedAccountStatus::Invited
        );
        Ok(())
    }

    #[test]
    fn drive_access_lists_only_individual_accounts_owner_first() -> anyhow::Result<()> {
        let mut deleted = drive("gone", User, Writer, "gone@example.com");
        deleted.deleted = true;
        let list = AuthorizedAccountList::from(vec![
            drive("w2", User, Writer, "zoe@example.com"),
            drive("anyone", Anyone, Reader, ""),
            drive("domain", Domain, Writer, "example.com"),
            drive("o", User, Owner, "owner@example.com"),
            drive("r", User, Reader, "Reader@Example.com"),
            drive("w1", User, Writer, "amy@example.com"),
            drive("dup", User, Writer, "AMY@example.com"),
            drive("bad", User, Writer, "not-an-email"),
            deleted,
        ]);
        assert_eq!(
            emails(&list),
            vec![
                &AuthorizedAccountEmail::try_from("owner@example.com")?,
                &AuthorizedAccountEmail::try_from("amy@example.com")?,
                &AuthorizedAccountEmail::try_from("zoe@example.com")?,
                &AuthorizedAccountEmail::try_from("Reader@Example.com")?,
            ]
        );
        assert!(
            list.accounts
                .iter()
                .all(|account| account.status == AuthorizedAccountStatus::Active)
        );
        assert_eq!(
            list.accounts
                .get(1)
                .map(|account| account.access_id.as_str()),
            Some("w1")
        );
        Ok(())
    }

    #[test]
    fn icloud_access_lists_named_participants_and_pending_invites() -> anyhow::Result<()> {
        let list = AuthorizedAccountList::from(vec![
            participant(
                ICloudParticipantType::Owner,
                ReadWrite,
                Accepted,
                "owner@icloud.com",
            ),
            participant(PrivateUser, ReadWrite, Invited, "new@icloud.com"),
            participant(PrivateUser, ReadOnly, Accepted, "viewer@icloud.com"),
            participant(PrivateUser, ReadWrite, Removed, "left@icloud.com"),
            participant(PrivateUser, ReadWrite, Accepted, ""),
        ]);
        assert_eq!(
            emails(&list),
            vec![
                &AuthorizedAccountEmail::try_from("owner@icloud.com")?,
                &AuthorizedAccountEmail::try_from("new@icloud.com")?,
                &AuthorizedAccountEmail::try_from("viewer@icloud.com")?
            ]
        );
        assert_eq!(
            list.accounts.get(1).map(|account| account.status),
            Some(AuthorizedAccountStatus::Invited)
        );
        assert_eq!(
            list.accounts.get(2).map(|account| account.role),
            Some(AuthorizedAccountRole::Reader)
        );
        Ok(())
    }

    #[test]
    fn invites_name_a_listed_account_with_write_access() -> anyhow::Result<()> {
        let list = AuthorizedAccountList::from(vec![
            drive("o", User, Owner, "owner@example.com"),
            drive("w", User, Writer, "member@example.com"),
            drive("r", User, Reader, "viewer@example.com"),
        ]);
        assert_eq!(
            list.invite_account(" MEMBER@example.com ")?,
            &AuthorizedAccountEmail::try_from("member@example.com")?
        );
        assert_eq!(
            list.invite_account("owner@example.com")?,
            &AuthorizedAccountEmail::try_from("owner@example.com")?
        );
        assert_eq!(
            list.invite_account("viewer@example.com"),
            Err(ValidationError::AuthorizedAccountReadOnly)
        );
        assert_eq!(
            list.invite_account("stranger@example.com"),
            Err(ValidationError::AuthorizedAccountMissing)
        );
        Ok(())
    }

    #[test]
    fn additions_and_removals_respect_the_existing_list() -> anyhow::Result<()> {
        let folder = GoogleDriveFolderId::parse("folder-1")?;
        let list = || {
            folder.clone().permissions(vec![
                drive("o", User, Owner, "owner@example.com"),
                drive("w+/?", User, Writer, "member@example.com"),
                drive("..", User, Reader, "parent@example.com"),
            ])
        };
        let addition = list().addition(" new@example.com ")?;
        assert_eq!(addition.folder(), &folder);
        assert_eq!(
            serde_json::to_value(addition.email())?,
            serde_json::json!("new@example.com")
        );
        assert_eq!(
            list().addition("Member@example.com"),
            Err(ValidationError::AuthorizedAccountExists)
        );
        assert_eq!(
            list().addition(""),
            Err(ValidationError::SharedJoinerIdentityRequired)
        );
        assert_eq!(
            list().addition("nope"),
            Err(ValidationError::SharedJoinerIdentityInvalid)
        );
        let removal = list().removal("member@example.com")?;
        assert_eq!(removal.folder(), &folder);
        assert_eq!(
            removal.permission_url(),
            Ok(Url::parse(
                "https://www.googleapis.com/drive/v3/files/folder-1/permissions/w%2B%2F%3F"
            )?)
        );
        assert_eq!(
            list().removal("parent@example.com")?.permission_url(),
            Err(DrivePermissionUrlError::InvalidPermission)
        );
        assert_eq!(
            list().removal("owner@example.com"),
            Err(ValidationError::AuthorizedAccountOwner)
        );
        assert_eq!(
            list().removal("stranger@example.com"),
            Err(ValidationError::AuthorizedAccountMissing)
        );
        Ok(())
    }

    #[test]
    fn deserialized_lists_reject_implausible_emails() -> anyhow::Result<()> {
        let valid = serde_json::json!({
            "accounts": [{
                "email": "member@example.com",
                "role": "writer",
                "status": "active",
                "accessId": "w"
            }]
        });
        let list: AuthorizedAccountList = serde_json::from_value(valid)?;
        assert_eq!(
            emails(&list),
            vec![&AuthorizedAccountEmail::try_from("member@example.com")?]
        );
        let forged = serde_json::json!({
            "accounts": [{
                "email": "not-an-email",
                "role": "owner",
                "status": "active",
                "accessId": "o"
            }]
        });
        assert!(serde_json::from_value::<AuthorizedAccountList>(forged).is_err());
        Ok(())
    }

    #[test]
    fn joiners_must_sign_in_with_the_invited_account() {
        assert!(
            JoinerAccountCheck {
                invited: "Member@Example.com",
                signed_in: " member@example.com ",
            }
            .verify()
            .is_ok()
        );
        assert_eq!(
            JoinerAccountCheck {
                invited: "member@example.com",
                signed_in: "other@example.com",
            }
            .verify(),
            Err(ValidationError::JoinerAccountMismatch)
        );
        assert_eq!(
            JoinerAccountCheck {
                invited: "member@example.com",
                signed_in: "",
            }
            .verify(),
            Err(ValidationError::JoinerAccountMismatch)
        );
    }
}
