//! Immutable application capability selected once by each isolated web app.
//!
//! Nook compiles and optimizes one shared WASM library. Each independently
//! built app configures its capability before constructing a manager, and the
//! capability cannot be changed for the lifetime of that browser realm.

use std::cell::Cell;

use nook_core::VaultApplication;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ConfiguredVaultApplication {
    application: nook_core::VaultApplication,
}
#[derive(Clone, Copy)]
enum ApplicationConfiguration {
    Unconfigured,
    Configured(ConfiguredVaultApplication),
}

thread_local! {
    static CONFIGURED_APPLICATION: Cell<ApplicationConfiguration> = const { Cell::new(ApplicationConfiguration::Unconfigured) };
}

impl ConfiguredVaultApplication {
    pub(crate) fn extension_configured() -> bool {
        CONFIGURED_APPLICATION.with(|configured| matches!(configured.get(),
            ApplicationConfiguration::Configured(value) if value.application == nook_core::VaultApplication::Extension))
    }

    pub(crate) fn simple_configured() -> bool {
        CONFIGURED_APPLICATION.with(|configured| matches!(configured.get(),
            ApplicationConfiguration::Configured(value) if value.application == nook_core::VaultApplication::Simple))
    }

    /// Unified development writes the same baseline database as the original Simple app.
    /// Its chooser may inspect known local copies without acquiring Simple migration access.
    pub(crate) fn can_inspect_simple_copies() -> bool {
        CONFIGURED_APPLICATION.with(|configured| matches!(configured.get(),
            ApplicationConfiguration::Configured(value) if matches!(value.application,
                nook_core::VaultApplication::Simple | nook_core::VaultApplication::UnifiedDevelopment)))
    }

    pub fn configure_vault_application(application: VaultApplication) {
        match CONFIGURED_APPLICATION.get() {
            ApplicationConfiguration::Unconfigured => CONFIGURED_APPLICATION.set(
                ApplicationConfiguration::Configured(ConfiguredVaultApplication { application }),
            ),
            ApplicationConfiguration::Configured(existing)
                if existing.application == application => {}
            ApplicationConfiguration::Configured(existing) => panic!(
                "WASM application already configured as {}; cannot change it to {}",
                match existing.application {
                    VaultApplication::UnifiedDevelopment => "unified-development",
                    VaultApplication::Simple => "simple",
                    VaultApplication::Sentinel => "sentinel",
                    VaultApplication::Extension => "extension",
                },
                match application {
                    VaultApplication::UnifiedDevelopment => "unified-development",
                    VaultApplication::Simple => "simple",
                    VaultApplication::Sentinel => "sentinel",
                    VaultApplication::Extension => "extension",
                },
            ),
        }
    }
}

impl ConfiguredVaultApplication {
    #[must_use]
    pub fn configured_vault_application() -> nook_core::VaultApplication {
        CONFIGURED_APPLICATION.with(|configured| match configured.get() {
            ApplicationConfiguration::Configured(configured) => configured.application,
            ApplicationConfiguration::Unconfigured => {
                #[cfg(test)]
                {
                    VaultApplication::UnifiedDevelopment
                }
                #[cfg(not(test))]
                panic!("WASM application capability was not configured before use")
            }
        })
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::ConfiguredVaultApplication;
    use nook_core::VaultApplication;
    use std::{panic, thread};

    #[test]
    fn inventory_access_is_independent_of_simple_mutation_access() -> anyhow::Result<()> {
        for (application, inventory, simple) in [
            (VaultApplication::UnifiedDevelopment, true, false),
            (VaultApplication::Simple, true, true),
            (VaultApplication::Sentinel, false, false),
            (VaultApplication::Extension, false, false),
        ] {
            thread::spawn(move || {
                assert!(!ConfiguredVaultApplication::can_inspect_simple_copies());
                ConfiguredVaultApplication::configure_vault_application(application);
                assert_eq!(
                    ConfiguredVaultApplication::can_inspect_simple_copies(),
                    inventory
                );
                assert_eq!(ConfiguredVaultApplication::simple_configured(), simple);
            })
            .join()
            .map_err(|_| anyhow::anyhow!("inventory capability test thread panicked"))?;
        }
        Ok(())
    }

    #[test]
    fn application_configuration_is_idempotent_and_immutable() -> anyhow::Result<()> {
        thread::spawn(|| {
            ConfiguredVaultApplication::configure_vault_application(VaultApplication::Simple);
            ConfiguredVaultApplication::configure_vault_application(VaultApplication::Simple);
            assert_eq!(
                ConfiguredVaultApplication::configured_vault_application(),
                VaultApplication::Simple
            );

            let changed = panic::catch_unwind(|| {
                ConfiguredVaultApplication::configure_vault_application(VaultApplication::Sentinel);
            });
            assert!(changed.is_err());
            assert_eq!(
                ConfiguredVaultApplication::configured_vault_application(),
                VaultApplication::Simple
            );
        })
        .join()
        .map_err(|_| anyhow::anyhow!("application configuration test thread panicked"))?;
        Ok(())
    }
}
