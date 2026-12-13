//! Day-2 health of a keyring, shared by every host application.
//!
//! A keyring is safe once it survives two losses, built in this order: a
//! copy outside this browser (any sync provider), then a second device that
//! can open it (which joins through a cloud provider). Apps on one device,
//! as the web app and the browser extension in its browser, are one device.
//! The assessment names the stage reached, the single next step, how firmly
//! to ask for it, and the checklist of both protections with what each still
//! needs.
//!
//! After the protections, the checklist offers the browser extension where
//! the host app can run it: it fills passwords from the keyring's vaults on
//! websites. It protects nothing, so it never changes the stage, the next
//! step, or the nudge.

use std::slice;

use serde::{Deserialize, Serialize};
use tsify::Tsify;

/// How far a keyring is protected against loss.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyringHealthStage {
    /// Only this browser holds the keyring and its vaults.
    LocalOnly,
    /// A sync provider keeps a copy; only this device can open it.
    CopyKept,
    /// A sync provider keeps a copy and another device can open it.
    MultiDevice,
}

/// The one thing that protects the keyring most right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyringNextStep {
    /// Keep a copy outside this browser.
    AddSyncProvider,
    /// The copy is local; devices join only through a cloud provider.
    AddCloudProvider,
    /// Let a second device open the keyring.
    AddDevice,
    /// Install the browser extension in this browser.
    InstallExtension,
    /// Let the installed browser extension join the keyring.
    ConnectExtension,
    /// Nothing is missing.
    Done,
}

/// How firmly the next step is asked for outside keyring management.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyringNudge {
    /// Nothing at risk yet, or nothing missing.
    Quiet,
    /// Worth doing soon.
    Suggest,
    /// Many items live only in this browser.
    Urge,
}

/// One task of the keyring's checklist, in the order they are offered: the
/// two losses it is protected against, then the browser extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyringProtectionTask {
    /// A sync provider keeps a copy: clearing this browser loses nothing.
    CopyOutsideBrowser,
    /// Another device opens the keyring: losing this one loses nothing.
    SecondDevice,
    /// The browser extension joins the keyring: Nook fills passwords from
    /// its vaults on websites.
    BrowserExtension,
}

/// Where one protection task stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyringProtectionTaskState {
    Done,
    /// Can be done now, through the task's action.
    Open,
    /// Waits for an earlier task: a device joins through the copy.
    Blocked,
}

/// One row of the protection checklist: the task, where it stands, and the
/// step it offers. An open or blocked task offers the step that completes it.
/// A kept copy offers another sync provider while the second device is still
/// to be added through a cloud one, so a second copy can be added before the
/// first device is lost; otherwise a done task offers `Done`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyringProtectionStep {
    pub task: KeyringProtectionTask,
    pub state: KeyringProtectionTaskState,
    pub action: KeyringNextStep,
}

/// Whether the host app offers the browser extension in this browser, and
/// whether it is installed there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserExtensionInstallation {
    /// The app has no extension, or this browser cannot run it.
    NotOffered,
    NotInstalled,
    Installed,
}

/// Whether a browser extension on this device is a member of the keyring.
/// The extension joins as an app beside the web app, on the same device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum BrowserExtensionMembership {
    Joined,
    NotJoined,
}

/// The browser extension's place in the checklist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyringExtensionStep {
    /// The app does not offer the extension here: no row.
    NotOffered,
    Offered(KeyringProtectionStep),
}

/// Every checklist task, in order, finished ones included: both protections,
/// then the browser extension where it is offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyringProtectionChecklist {
    pub protections: [KeyringProtectionStep; 2],
    pub extension: KeyringExtensionStep,
}

/// Number of checklist steps: all of them, or the finished ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyringProtectionStepCount(usize);

impl From<usize> for KeyringProtectionStepCount {
    fn from(value: usize) -> Self {
        Self(value)
    }
}

impl From<KeyringProtectionStepCount> for usize {
    fn from(value: KeyringProtectionStepCount) -> Self {
        value.0
    }
}

/// How far the checklist has come: its finished steps out of every step it
/// lists. Only a checklist counts it, so the done count never exceeds the
/// total.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyringProtectionProgress {
    done: KeyringProtectionStepCount,
    total: KeyringProtectionStepCount,
}

impl KeyringProtectionProgress {
    #[must_use]
    pub const fn done(self) -> KeyringProtectionStepCount {
        self.done
    }

    #[must_use]
    pub const fn total(self) -> KeyringProtectionStepCount {
        self.total
    }
}

impl KeyringExtensionStep {
    /// The extension's row: none where the app does not offer it; install it,
    /// connect the installed one, or done once it has joined.
    const fn assess(
        installation: BrowserExtensionInstallation,
        membership: BrowserExtensionMembership,
    ) -> Self {
        let (state, action) = match (installation, membership) {
            (BrowserExtensionInstallation::NotOffered, _) => return Self::NotOffered,
            (BrowserExtensionInstallation::NotInstalled, _) => (
                KeyringProtectionTaskState::Open,
                KeyringNextStep::InstallExtension,
            ),
            (BrowserExtensionInstallation::Installed, BrowserExtensionMembership::NotJoined) => (
                KeyringProtectionTaskState::Open,
                KeyringNextStep::ConnectExtension,
            ),
            (BrowserExtensionInstallation::Installed, BrowserExtensionMembership::Joined) => {
                (KeyringProtectionTaskState::Done, KeyringNextStep::Done)
            }
        };
        Self::Offered(KeyringProtectionStep {
            task: KeyringProtectionTask::BrowserExtension,
            state,
            action,
        })
    }
}

impl KeyringProtectionChecklist {
    /// The rows in order, the extension's last where it is offered.
    pub fn steps(&self) -> impl Iterator<Item = KeyringProtectionStep> + '_ {
        let extension: &[KeyringProtectionStep] = match &self.extension {
            KeyringExtensionStep::NotOffered => &[],
            KeyringExtensionStep::Offered(step) => slice::from_ref(step),
        };
        self.protections.iter().chain(extension).copied()
    }

    /// Finished rows out of every row, the extension's included where it is
    /// offered.
    #[must_use]
    pub fn progress(&self) -> KeyringProtectionProgress {
        KeyringProtectionProgress {
            done: self
                .steps()
                .filter(|step| step.state == KeyringProtectionTaskState::Done)
                .count()
                .into(),
            total: self.steps().count().into(),
        }
    }
}

/// Stored items at which a browser-only keyring is urged to keep a copy.
const URGE_AT_STORED_ITEMS: usize = 10;

/// Named values required by `KeyringHealth::assess`.
#[derive(Debug, Clone, Copy)]
pub struct KeyringHealthAssessment {
    /// Sync providers that keep a copy of the keyring and its vaults.
    pub copy_provider_count: crate::VaultSyncProviderCount,
    /// Of those, providers another device can reach to join.
    pub device_join_provider_count: crate::VaultSyncProviderCount,
    /// Devices whose apps can open the keyring, this one included. Apps on
    /// one device count once: losing it loses them all.
    pub device_count: crate::EnrolledDeviceCount,
    /// Items stored in the open vault.
    pub stored_item_count: crate::SecretRecordCount,
    /// Whether this browser has the extension the app offers.
    pub extension_installation: BrowserExtensionInstallation,
    /// Whether an extension on this device has joined the keyring.
    pub extension_membership: BrowserExtensionMembership,
}

/// Where a keyring stands and what to ask for next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyringHealth {
    pub stage: KeyringHealthStage,
    pub next_step: KeyringNextStep,
    pub nudge: KeyringNudge,
    pub checklist: KeyringProtectionChecklist,
}

impl KeyringHealth {
    #[must_use]
    pub const fn assess(request: KeyringHealthAssessment) -> Self {
        let KeyringHealthAssessment {
            copy_provider_count,
            device_join_provider_count,
            device_count,
            stored_item_count,
            extension_installation,
            extension_membership,
        } = request;
        let stage = if copy_provider_count.is_zero() {
            KeyringHealthStage::LocalOnly
        } else if device_count.is_at_most_one() {
            KeyringHealthStage::CopyKept
        } else {
            KeyringHealthStage::MultiDevice
        };
        let next_step = match stage {
            KeyringHealthStage::LocalOnly => KeyringNextStep::AddSyncProvider,
            KeyringHealthStage::CopyKept if device_join_provider_count.is_zero() => {
                KeyringNextStep::AddCloudProvider
            }
            KeyringHealthStage::CopyKept => KeyringNextStep::AddDevice,
            KeyringHealthStage::MultiDevice => KeyringNextStep::Done,
        };
        let nudge = match (next_step, stage) {
            (KeyringNextStep::Done, _) => KeyringNudge::Quiet,
            _ if stored_item_count.is_zero() => KeyringNudge::Quiet,
            (_, KeyringHealthStage::LocalOnly)
                if stored_item_count.is_at_least(URGE_AT_STORED_ITEMS) =>
            {
                KeyringNudge::Urge
            }
            _ => KeyringNudge::Suggest,
        };
        let copy = if copy_provider_count.is_zero() {
            KeyringProtectionStep {
                task: KeyringProtectionTask::CopyOutsideBrowser,
                state: KeyringProtectionTaskState::Open,
                action: KeyringNextStep::AddSyncProvider,
            }
        } else if device_count.is_at_most_one() && !device_join_provider_count.is_zero() {
            KeyringProtectionStep {
                task: KeyringProtectionTask::CopyOutsideBrowser,
                state: KeyringProtectionTaskState::Done,
                action: KeyringNextStep::AddSyncProvider,
            }
        } else {
            KeyringProtectionStep {
                task: KeyringProtectionTask::CopyOutsideBrowser,
                state: KeyringProtectionTaskState::Done,
                action: KeyringNextStep::Done,
            }
        };
        let second_device = if !device_count.is_at_most_one() {
            KeyringProtectionStep {
                task: KeyringProtectionTask::SecondDevice,
                state: KeyringProtectionTaskState::Done,
                action: KeyringNextStep::Done,
            }
        } else if copy_provider_count.is_zero() {
            KeyringProtectionStep {
                task: KeyringProtectionTask::SecondDevice,
                state: KeyringProtectionTaskState::Blocked,
                action: KeyringNextStep::AddSyncProvider,
            }
        } else if device_join_provider_count.is_zero() {
            KeyringProtectionStep {
                task: KeyringProtectionTask::SecondDevice,
                state: KeyringProtectionTaskState::Open,
                action: KeyringNextStep::AddCloudProvider,
            }
        } else {
            KeyringProtectionStep {
                task: KeyringProtectionTask::SecondDevice,
                state: KeyringProtectionTaskState::Open,
                action: KeyringNextStep::AddDevice,
            }
        };
        let extension = KeyringExtensionStep::assess(extension_installation, extension_membership);
        Self {
            stage,
            next_step,
            nudge,
            checklist: KeyringProtectionChecklist {
                protections: [copy, second_device],
                extension,
            },
        }
    }

    /// Both protections are done: the keyring survives both losses.
    #[must_use]
    pub fn is_protected(&self) -> bool {
        self.checklist
            .protections
            .iter()
            .all(|step| step.state == KeyringProtectionTaskState::Done)
    }

    /// Every row of the checklist is done, the extension's included.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.checklist
            .steps()
            .all(|step| step.state == KeyringProtectionTaskState::Done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assess(copies: usize, joinable: usize, apps: usize, items: usize) -> KeyringHealth {
        with_extension(
            [copies, joinable, apps, items],
            BrowserExtensionInstallation::NotOffered,
            BrowserExtensionMembership::NotJoined,
        )
    }

    fn with_extension(
        counts: [usize; 4],
        installation: BrowserExtensionInstallation,
        membership: BrowserExtensionMembership,
    ) -> KeyringHealth {
        let [copies, joinable, apps, items] = counts;
        KeyringHealth::assess(KeyringHealthAssessment {
            copy_provider_count: copies.into(),
            device_join_provider_count: joinable.into(),
            device_count: apps.into(),
            stored_item_count: items.into(),
            extension_installation: installation,
            extension_membership: membership,
        })
    }

    #[test]
    fn a_browser_only_keyring_asks_for_a_copy_first() {
        let health = assess(0, 0, 1, 3);

        assert_eq!(health.stage, KeyringHealthStage::LocalOnly);
        assert_eq!(health.next_step, KeyringNextStep::AddSyncProvider);
        assert_eq!(health.nudge, KeyringNudge::Suggest);
    }

    #[test]
    fn stays_quiet_while_nothing_is_stored() {
        let health = assess(0, 0, 1, 0);

        assert_eq!(health.next_step, KeyringNextStep::AddSyncProvider);
        assert_eq!(health.nudge, KeyringNudge::Quiet);
    }

    #[test]
    fn urges_a_copy_once_many_items_live_only_here() {
        assert_eq!(assess(0, 0, 1, 9).nudge, KeyringNudge::Suggest);
        assert_eq!(assess(0, 0, 1, 10).nudge, KeyringNudge::Urge);
    }

    #[test]
    fn a_local_copy_still_needs_a_cloud_provider_before_devices_can_join() {
        let health = assess(1, 0, 1, 25);

        assert_eq!(health.stage, KeyringHealthStage::CopyKept);
        assert_eq!(health.next_step, KeyringNextStep::AddCloudProvider);
        assert_eq!(health.nudge, KeyringNudge::Suggest);
    }

    #[test]
    fn a_cloud_copy_asks_for_a_second_device() {
        let health = assess(1, 1, 1, 25);

        assert_eq!(health.stage, KeyringHealthStage::CopyKept);
        assert_eq!(health.next_step, KeyringNextStep::AddDevice);
    }

    #[test]
    fn two_apps_and_a_copy_need_nothing_more() {
        let health = assess(2, 1, 2, 40);

        assert_eq!(health.stage, KeyringHealthStage::MultiDevice);
        assert_eq!(health.next_step, KeyringNextStep::Done);
        assert_eq!(health.nudge, KeyringNudge::Quiet);
    }

    #[test]
    fn losing_every_provider_falls_back_to_keeping_a_copy() {
        let health = assess(0, 0, 2, 40);

        assert_eq!(health.stage, KeyringHealthStage::LocalOnly);
        assert_eq!(health.next_step, KeyringNextStep::AddSyncProvider);
        assert_eq!(health.nudge, KeyringNudge::Urge);
    }

    fn step(
        task: KeyringProtectionTask,
        state: KeyringProtectionTaskState,
        action: KeyringNextStep,
    ) -> KeyringProtectionStep {
        KeyringProtectionStep {
            task,
            state,
            action,
        }
    }

    #[test]
    fn a_new_keyring_lists_both_protections_with_the_device_waiting_on_the_copy() {
        let health = assess(0, 0, 1, 0);

        assert_eq!(
            health.checklist.protections,
            [
                step(
                    KeyringProtectionTask::CopyOutsideBrowser,
                    KeyringProtectionTaskState::Open,
                    KeyringNextStep::AddSyncProvider,
                ),
                step(
                    KeyringProtectionTask::SecondDevice,
                    KeyringProtectionTaskState::Blocked,
                    KeyringNextStep::AddSyncProvider,
                ),
            ]
        );
        assert!(!health.is_protected());
    }

    #[test]
    fn a_local_copy_checks_off_the_copy_and_asks_for_a_cloud_provider_to_add_a_device() {
        let health = assess(1, 0, 1, 5);

        assert_eq!(
            health.checklist.protections,
            [
                step(
                    KeyringProtectionTask::CopyOutsideBrowser,
                    KeyringProtectionTaskState::Done,
                    KeyringNextStep::Done,
                ),
                step(
                    KeyringProtectionTask::SecondDevice,
                    KeyringProtectionTaskState::Open,
                    KeyringNextStep::AddCloudProvider,
                ),
            ]
        );
    }

    #[test]
    fn a_cloud_copy_leaves_only_the_second_device_open() {
        let health = assess(1, 1, 1, 5);

        assert_eq!(
            health.checklist.protections[0],
            step(
                KeyringProtectionTask::CopyOutsideBrowser,
                KeyringProtectionTaskState::Done,
                KeyringNextStep::AddSyncProvider,
            ),
            "until a second device joins, the kept copy offers another provider"
        );
        assert_eq!(
            health.checklist.protections[1],
            step(
                KeyringProtectionTask::SecondDevice,
                KeyringProtectionTaskState::Open,
                KeyringNextStep::AddDevice,
            )
        );
        assert!(!health.is_protected());
    }

    #[test]
    fn a_copy_and_a_second_device_complete_the_checklist() {
        let health = assess(1, 1, 2, 5);

        assert!(health.is_protected());
        assert_eq!(health.next_step, KeyringNextStep::Done);
        assert_eq!(
            health.checklist.protections[0].action,
            KeyringNextStep::Done,
            "a second device ends the offer of another provider"
        );
    }

    #[test]
    fn removing_the_last_provider_reopens_only_the_copy() {
        let health = assess(0, 0, 2, 5);

        assert_eq!(
            health.checklist.protections[0].state,
            KeyringProtectionTaskState::Open
        );
        assert_eq!(
            health.checklist.protections[1].state,
            KeyringProtectionTaskState::Done
        );
        assert!(!health.is_protected());
    }

    #[test]
    fn an_app_without_the_extension_lists_only_the_protections() {
        let health = assess(1, 1, 2, 5);

        assert_eq!(health.checklist.extension, KeyringExtensionStep::NotOffered);
        assert_eq!(health.checklist.steps().count(), 2);
        assert!(health.is_complete());
    }

    #[test]
    fn a_browser_without_the_extension_is_asked_to_install_it_last() {
        let health = with_extension(
            [0, 0, 1, 0],
            BrowserExtensionInstallation::NotInstalled,
            BrowserExtensionMembership::NotJoined,
        );

        let tasks: Vec<_> = health.checklist.steps().map(|step| step.task).collect();
        assert_eq!(
            tasks,
            [
                KeyringProtectionTask::CopyOutsideBrowser,
                KeyringProtectionTask::SecondDevice,
                KeyringProtectionTask::BrowserExtension,
            ]
        );
        assert_eq!(
            health.checklist.extension,
            KeyringExtensionStep::Offered(step(
                KeyringProtectionTask::BrowserExtension,
                KeyringProtectionTaskState::Open,
                KeyringNextStep::InstallExtension,
            ))
        );
    }

    #[test]
    fn an_installed_extension_that_has_not_joined_is_asked_to_connect() {
        let health = with_extension(
            [0, 0, 1, 0],
            BrowserExtensionInstallation::Installed,
            BrowserExtensionMembership::NotJoined,
        );

        assert_eq!(
            health.checklist.extension,
            KeyringExtensionStep::Offered(step(
                KeyringProtectionTask::BrowserExtension,
                KeyringProtectionTaskState::Open,
                KeyringNextStep::ConnectExtension,
            ))
        );
    }

    #[test]
    fn the_extension_never_changes_how_the_keyring_is_protected() {
        let without = assess(0, 0, 1, 12);
        let with = with_extension(
            [0, 0, 1, 12],
            BrowserExtensionInstallation::NotInstalled,
            BrowserExtensionMembership::NotJoined,
        );

        assert_eq!(with.stage, without.stage);
        assert_eq!(with.next_step, KeyringNextStep::AddSyncProvider);
        assert_eq!(with.nudge, without.nudge);
        assert_eq!(with.checklist.protections, without.checklist.protections);
    }

    #[test]
    fn a_protected_keyring_is_complete_only_once_the_extension_has_joined() {
        let waiting = with_extension(
            [1, 1, 2, 5],
            BrowserExtensionInstallation::Installed,
            BrowserExtensionMembership::NotJoined,
        );
        assert!(waiting.is_protected());
        assert!(!waiting.is_complete());

        let joined = with_extension(
            [1, 1, 2, 5],
            BrowserExtensionInstallation::Installed,
            BrowserExtensionMembership::Joined,
        );
        assert!(joined.is_complete());
    }

    fn progress(health: &KeyringHealth) -> (usize, usize) {
        let progress = health.checklist.progress();
        (progress.done().into(), progress.total().into())
    }

    #[test]
    fn progress_counts_only_the_protections_where_the_extension_is_not_offered() {
        assert_eq!(progress(&assess(0, 0, 1, 0)), (0, 2));
        assert_eq!(
            progress(&assess(1, 1, 1, 5)),
            (1, 2),
            "a kept copy counts once, whatever it still offers"
        );
        assert_eq!(progress(&assess(0, 0, 2, 5)), (1, 2));
        assert_eq!(progress(&assess(1, 1, 2, 5)), (2, 2));
    }

    #[test]
    fn progress_counts_the_offered_extension_as_a_third_step() {
        let protected = with_extension(
            [1, 1, 2, 5],
            BrowserExtensionInstallation::Installed,
            BrowserExtensionMembership::NotJoined,
        );
        assert_eq!(progress(&protected), (2, 3));

        let extension_first = with_extension(
            [0, 0, 1, 0],
            BrowserExtensionInstallation::Installed,
            BrowserExtensionMembership::Joined,
        );
        assert_eq!(
            progress(&extension_first),
            (1, 3),
            "a joined extension counts before any protection is done"
        );
    }

    #[test]
    fn a_complete_checklist_reports_every_step_done() {
        let complete = with_extension(
            [1, 1, 2, 5],
            BrowserExtensionInstallation::Installed,
            BrowserExtensionMembership::Joined,
        );
        assert!(complete.is_complete());
        assert_eq!(progress(&complete), (3, 3));
    }

    #[test]
    fn a_joined_extension_that_was_removed_from_this_browser_asks_to_install_again() {
        let health = with_extension(
            [1, 1, 2, 5],
            BrowserExtensionInstallation::NotInstalled,
            BrowserExtensionMembership::Joined,
        );

        assert_eq!(
            health.checklist.extension,
            KeyringExtensionStep::Offered(step(
                KeyringProtectionTask::BrowserExtension,
                KeyringProtectionTaskState::Open,
                KeyringNextStep::InstallExtension,
            ))
        );
    }
}
