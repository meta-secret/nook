//! Classify each provider row once. A single-account request reports validation
//! errors, while a listing keeps eligible siblings, even alongside invalid rows.

use super::{
    AuthorizedAccount, AuthorizedAccountEmail, AuthorizedAccountList, AuthorizedAccountRole,
    AuthorizedAccountStatus, DrivePermissionObservation, DrivePermissionRole, DrivePermissionType,
    ICloudAcceptanceStatus, ICloudParticipantObservation, ICloudParticipantPermission,
    ICloudParticipantType, ValidationError,
};

enum DrivePermissionDecision {
    Eligible(AuthorizedAccount),
    Deleted,
    NonUser,
    UnknownType,
    MissingId,
    UnknownRole,
    InvalidEmail(ValidationError),
}

impl From<DrivePermissionObservation> for DrivePermissionDecision {
    fn from(observation: DrivePermissionObservation) -> Self {
        match observation {
            DrivePermissionObservation { deleted: true, .. } => return Self::Deleted,
            DrivePermissionObservation {
                permission_type:
                    DrivePermissionType::Group
                    | DrivePermissionType::Domain
                    | DrivePermissionType::Anyone,
                ..
            } => return Self::NonUser,
            DrivePermissionObservation {
                permission_type: DrivePermissionType::Unknown,
                ..
            } => return Self::UnknownType,
            DrivePermissionObservation {
                permission_type: DrivePermissionType::User,
                ..
            } => {}
        }
        let access_id = match observation.id.trim() {
            "" => return Self::MissingId,
            id => id,
        };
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
            DrivePermissionRole::Unknown => return Self::UnknownRole,
        };
        match AuthorizedAccountEmail::try_from(observation.email_address) {
            Ok(email) => Self::Eligible(AuthorizedAccount {
                email,
                role,
                status: AuthorizedAccountStatus::Active,
                access_id: access_id.to_owned(),
            }),
            Err(cause) => Self::InvalidEmail(cause),
        }
    }
}

impl TryFrom<DrivePermissionObservation> for AuthorizedAccount {
    type Error = ValidationError;

    fn try_from(observation: DrivePermissionObservation) -> Result<Self, Self::Error> {
        match DrivePermissionDecision::from(observation) {
            DrivePermissionDecision::Eligible(account) => Ok(account),
            DrivePermissionDecision::InvalidEmail(cause) => Err(cause),
            DrivePermissionDecision::Deleted
            | DrivePermissionDecision::NonUser
            | DrivePermissionDecision::UnknownType
            | DrivePermissionDecision::MissingId
            | DrivePermissionDecision::UnknownRole => {
                Err(ValidationError::AuthorizedAccountMissing)
            }
        }
    }
}

impl From<Vec<DrivePermissionObservation>> for AuthorizedAccountList {
    fn from(permissions: Vec<DrivePermissionObservation>) -> Self {
        let mut accounts = Vec::new();
        for permission in permissions {
            match DrivePermissionDecision::from(permission) {
                DrivePermissionDecision::Eligible(account) => accounts.push(account),
                DrivePermissionDecision::Deleted
                | DrivePermissionDecision::NonUser
                | DrivePermissionDecision::UnknownType
                | DrivePermissionDecision::MissingId
                | DrivePermissionDecision::UnknownRole
                | DrivePermissionDecision::InvalidEmail(_) => {}
            }
        }
        Self::ordered(accounts)
    }
}

/// The eligible account owns its active or invited status.
enum ShareParticipantDecision {
    Eligible(AuthorizedAccount),
    Removed,
    UnknownStatus,
    UnknownType,
    UnknownPermission,
    InvalidEmail(ValidationError),
}

impl From<ICloudParticipantObservation> for ShareParticipantDecision {
    fn from(observation: ICloudParticipantObservation) -> Self {
        let status = match observation.acceptance_status {
            ICloudAcceptanceStatus::Accepted => AuthorizedAccountStatus::Active,
            ICloudAcceptanceStatus::Invited | ICloudAcceptanceStatus::Pending => {
                AuthorizedAccountStatus::Invited
            }
            ICloudAcceptanceStatus::Removed => return Self::Removed,
            ICloudAcceptanceStatus::Unknown => return Self::UnknownStatus,
        };
        let role = match observation.participant_type {
            ICloudParticipantType::Owner => AuthorizedAccountRole::Owner,
            ICloudParticipantType::Unknown => return Self::UnknownType,
            ICloudParticipantType::Administrator
            | ICloudParticipantType::PrivateUser
            | ICloudParticipantType::PublicUser => match observation.permission {
                ICloudParticipantPermission::ReadWrite => AuthorizedAccountRole::Writer,
                ICloudParticipantPermission::ReadOnly => AuthorizedAccountRole::Reader,
                ICloudParticipantPermission::Unknown => return Self::UnknownPermission,
            },
        };
        match AuthorizedAccountEmail::try_from(observation.email_address) {
            Ok(email) => Self::Eligible(AuthorizedAccount {
                email,
                role,
                status,
                access_id: observation.participant_id.trim().to_owned(),
            }),
            Err(cause) => Self::InvalidEmail(cause),
        }
    }
}

impl TryFrom<ICloudParticipantObservation> for AuthorizedAccount {
    type Error = ValidationError;

    fn try_from(observation: ICloudParticipantObservation) -> Result<Self, Self::Error> {
        match ShareParticipantDecision::from(observation) {
            ShareParticipantDecision::Eligible(account) => Ok(account),
            ShareParticipantDecision::InvalidEmail(cause) => Err(cause),
            ShareParticipantDecision::Removed
            | ShareParticipantDecision::UnknownStatus
            | ShareParticipantDecision::UnknownType
            | ShareParticipantDecision::UnknownPermission => {
                Err(ValidationError::AuthorizedAccountMissing)
            }
        }
    }
}

impl From<Vec<ICloudParticipantObservation>> for AuthorizedAccountList {
    fn from(participants: Vec<ICloudParticipantObservation>) -> Self {
        let mut accounts = Vec::new();
        for participant in participants {
            match ShareParticipantDecision::from(participant) {
                ShareParticipantDecision::Eligible(account) => accounts.push(account),
                ShareParticipantDecision::Removed
                | ShareParticipantDecision::UnknownStatus
                | ShareParticipantDecision::UnknownType
                | ShareParticipantDecision::UnknownPermission
                | ShareParticipantDecision::InvalidEmail(_) => {}
            }
        }
        Self::ordered(accounts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_distinguishes_exclusions_before_validating_the_address() {
        let mut row = DrivePermissionObservation {
            deleted: true,
            ..DrivePermissionObservation::default()
        };
        assert!(matches!(
            DrivePermissionDecision::from(row.clone()),
            DrivePermissionDecision::Deleted
        ));
        row.deleted = false;
        assert!(matches!(
            DrivePermissionDecision::from(row.clone()),
            DrivePermissionDecision::UnknownType
        ));
        for kind in [
            DrivePermissionType::Group,
            DrivePermissionType::Domain,
            DrivePermissionType::Anyone,
        ] {
            row.permission_type = kind;
            assert!(matches!(
                DrivePermissionDecision::from(row.clone()),
                DrivePermissionDecision::NonUser
            ));
        }
        row.permission_type = DrivePermissionType::User;
        row.id = "  ".into();
        assert!(matches!(
            DrivePermissionDecision::from(row.clone()),
            DrivePermissionDecision::MissingId
        ));
        row.id = "permission".into();
        assert!(matches!(
            DrivePermissionDecision::from(row.clone()),
            DrivePermissionDecision::UnknownRole
        ));
        row.role = DrivePermissionRole::Writer;
        assert!(matches!(
            DrivePermissionDecision::from(row.clone()),
            DrivePermissionDecision::InvalidEmail(ValidationError::SharedJoinerIdentityRequired)
        ));
        row.email_address = "invalid".into();
        assert!(matches!(
            DrivePermissionDecision::from(row.clone()),
            DrivePermissionDecision::InvalidEmail(ValidationError::SharedJoinerIdentityInvalid)
        ));
        assert_eq!(
            AuthorizedAccount::try_from(row),
            Err(ValidationError::SharedJoinerIdentityInvalid)
        );
    }

    #[test]
    fn cloudkit_distinguishes_status_type_permission_and_email_rejections() {
        let mut row = ICloudParticipantObservation {
            acceptance_status: ICloudAcceptanceStatus::Removed,
            ..ICloudParticipantObservation::default()
        };
        assert!(matches!(
            ShareParticipantDecision::from(row.clone()),
            ShareParticipantDecision::Removed
        ));
        row.acceptance_status = ICloudAcceptanceStatus::Unknown;
        assert!(matches!(
            ShareParticipantDecision::from(row.clone()),
            ShareParticipantDecision::UnknownStatus
        ));
        row.acceptance_status = ICloudAcceptanceStatus::Accepted;
        assert!(matches!(
            ShareParticipantDecision::from(row.clone()),
            ShareParticipantDecision::UnknownType
        ));
        row.participant_type = ICloudParticipantType::PrivateUser;
        assert!(matches!(
            ShareParticipantDecision::from(row.clone()),
            ShareParticipantDecision::UnknownPermission
        ));
        row.permission = ICloudParticipantPermission::ReadWrite;
        assert!(matches!(
            ShareParticipantDecision::from(row.clone()),
            ShareParticipantDecision::InvalidEmail(ValidationError::SharedJoinerIdentityRequired)
        ));
        row.email_address = "invalid".into();
        assert!(matches!(
            ShareParticipantDecision::from(row.clone()),
            ShareParticipantDecision::InvalidEmail(ValidationError::SharedJoinerIdentityInvalid)
        ));
        assert_eq!(
            AuthorizedAccount::try_from(row),
            Err(ValidationError::SharedJoinerIdentityInvalid)
        );
    }

    #[test]
    fn cloudkit_keeps_owners_and_pending_writers_among_rejected_siblings() -> anyhow::Result<()> {
        let owner = ICloudParticipantObservation {
            participant_type: ICloudParticipantType::Owner,
            acceptance_status: ICloudAcceptanceStatus::Accepted,
            email_address: "owner@example.com".into(),
            ..ICloudParticipantObservation::default()
        };
        let pending = ICloudParticipantObservation {
            participant_type: ICloudParticipantType::PrivateUser,
            permission: ICloudParticipantPermission::ReadWrite,
            acceptance_status: ICloudAcceptanceStatus::Pending,
            email_address: "joiner@example.com".into(),
            ..ICloudParticipantObservation::default()
        };
        let accounts = AuthorizedAccountList::from(vec![
            pending.clone(),
            ICloudParticipantObservation {
                acceptance_status: ICloudAcceptanceStatus::Unknown,
                email_address: "unconfirmed@example.com".into(),
                ..owner.clone()
            },
            ICloudParticipantObservation {
                permission: ICloudParticipantPermission::Unknown,
                email_address: "unverified@example.com".into(),
                ..pending
            },
            owner,
        ]);
        let [owner, invited] = accounts.accounts.as_slice() else {
            anyhow::bail!("only the owner and pending writer qualify");
        };
        assert_eq!(owner.role, AuthorizedAccountRole::Owner);
        assert_eq!(owner.status, AuthorizedAccountStatus::Active);
        assert_eq!(invited.status, AuthorizedAccountStatus::Invited);
        assert_eq!(
            accounts.invite_account("joiner@example.com")?,
            &invited.email
        );
        assert_eq!(
            accounts.invite_account("unconfirmed@example.com"),
            Err(ValidationError::AuthorizedAccountMissing)
        );
        Ok(())
    }
}
