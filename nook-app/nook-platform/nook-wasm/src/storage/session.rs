#[derive(Clone, Copy, strum::EnumString)]
pub(crate) enum VaultSessionLock {
    #[strum(serialize = "true", serialize = "1")]
    Locked,
    #[strum(serialize = "false", serialize = "0")]
    Unlocked,
}
const VAULT_SESSION_LOCKED_KEY: &str = "nook_vault_session_locked";

// Browser exceptions can contain untrusted data. Keep only the failed
// operation. Parsing the four supported spellings has a safe native cause.
#[derive(Debug, thiserror::Error)]
enum SessionLockFailure {
    #[error("Window unavailable")]
    NoWindow,
    #[error("Session storage access denied")]
    AccessDenied,
    #[error("Session storage unavailable")]
    Unavailable,
    #[error("Session lock read failed")]
    Read,
    #[error("Invalid session lock marker")]
    InvalidMarker(#[source] strum::ParseError),
    #[error("Session lock write failed")]
    Write,
    #[error("Session lock removal failed")]
    Remove,
}

impl VaultSessionLock {
    fn storage() -> Result<web_sys::Storage, SessionLockFailure> {
        web_sys::window()
            .ok_or(SessionLockFailure::NoWindow)?
            .session_storage()
            .map_err(|_exception| SessionLockFailure::AccessDenied)?
            .ok_or(SessionLockFailure::Unavailable)
    }

    fn read() -> Result<Self, SessionLockFailure> {
        let value = Self::storage()?
            .get_item(VAULT_SESSION_LOCKED_KEY)
            .map_err(|_exception| SessionLockFailure::Read)?;
        Self::decode(value.as_deref())
    }

    fn decode(value: Option<&str>) -> Result<Self, SessionLockFailure> {
        match value {
            None => Ok(Self::Unlocked),
            Some(marker) => marker.parse().map_err(SessionLockFailure::InvalidMarker),
        }
    }

    // This synchronous policy input gates automatic unlock and connection
    // after approval. Only a successful read can establish unlocked intent.
    fn explicitly_locked(read: Result<Self, SessionLockFailure>) -> bool {
        match read {
            Ok(Self::Locked) => true,
            Ok(Self::Unlocked) => false,
            Err(failure) => {
                tracing::warn!(
                    scope = "wasm-session",
                    action = "read-lock",
                    reason = %failure,
                    "automatic vault unlock blocked"
                );
                true
            }
        }
    }

    #[must_use]
    pub(crate) fn is_vault_session_locked() -> bool {
        Self::explicitly_locked(Self::read())
    }

    fn persist(self) -> Result<(), SessionLockFailure> {
        let storage = Self::storage()?;
        match self {
            Self::Locked => storage
                .set_item(VAULT_SESSION_LOCKED_KEY, "true")
                .map_err(|_exception| SessionLockFailure::Write),
            Self::Unlocked => storage
                .remove_item(VAULT_SESSION_LOCKED_KEY)
                .map_err(|_exception| SessionLockFailure::Remove),
        }
    }

    pub(crate) fn set_vault_session_locked(state: Self) {
        // The caller must still clear the unlocked session in memory.
        if let Err(failure) = state.persist() {
            tracing::warn!(
                scope = "wasm-session",
                action = "persist-lock",
                reason = %failure,
                "could not persist vault session lock"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn only_missing_or_explicitly_unlocked_markers_permit_auto_unlock() {
        for marker in [None, Some("false"), Some("0")] {
            assert!(!VaultSessionLock::explicitly_locked(
                VaultSessionLock::decode(marker)
            ));
        }
        for marker in ["true", "1"] {
            assert!(VaultSessionLock::explicitly_locked(
                VaultSessionLock::decode(Some(marker))
            ));
        }
        for failure in [
            SessionLockFailure::NoWindow,
            SessionLockFailure::AccessDenied,
            SessionLockFailure::Unavailable,
            SessionLockFailure::Read,
        ] {
            assert!(VaultSessionLock::explicitly_locked(Err(failure)));
        }
    }

    #[test]
    fn malformed_lock_marker_blocks_automatic_unlock_and_retains_safe_parse_cause() {
        let marker = VaultSessionLock::decode(Some("private-canary"));
        assert!(
            matches!(&marker, Err(error) if error.source().is_some_and(|cause| cause.is::<strum::ParseError>())
            && !format!("{error:?} {error}").contains("private-canary"))
        );
        assert!(VaultSessionLock::explicitly_locked(marker));
    }
}
