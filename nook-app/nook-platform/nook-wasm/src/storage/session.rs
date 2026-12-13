use gloo_storage::{SessionStorage, Storage};

#[derive(Clone, Copy, strum::EnumString)]
pub(crate) enum VaultSessionLock {
    #[strum(serialize = "true", serialize = "1")]
    Locked,
    #[strum(serialize = "false", serialize = "0")]
    Unlocked,
}
const VAULT_SESSION_LOCKED_KEY: &str = "nook_vault_session_locked";

impl VaultSessionLock {
    #[must_use]
    pub(crate) fn is_vault_session_locked() -> bool {
        if SessionStorage::get::<bool>(VAULT_SESSION_LOCKED_KEY).unwrap_or(false) {
            return true;
        }

        SessionStorage::raw()
            .get_item(VAULT_SESSION_LOCKED_KEY)
            .ok()
            .flatten()
            .is_some_and(|value| matches!(value.parse::<Self>(), Ok(Self::Locked)))
    }
}

impl VaultSessionLock {
    pub(crate) fn set_vault_session_locked(state: Self) {
        if matches!(state, Self::Locked) {
            drop(SessionStorage::set(VAULT_SESSION_LOCKED_KEY, true));
        } else {
            SessionStorage::delete(VAULT_SESSION_LOCKED_KEY);
        }
    }
}
