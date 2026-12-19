/** A fresh device's local setup: protect this device, then keep its vault.
 * Every path (a new passkey, a saved passkey, a device passphrase, or resuming a
 * keyring this browser already holds) walks the same two steps. */
export enum LocalSetupStep {
  /** Protect this device with a passkey or a device passphrase. */
  Protect = "protect",
  /** Sync the new vault with a cloud, or keep it on this device. */
  Storage = "storage",
  /** Create the first vault of a keyring this browser already holds. */
  Vault = "vault",
  /** The vault is saved on this device. */
  Ready = "ready",
}

export type LocalSetupPosition = {
  /** The step's 1-based place; protection is step 1. */
  readonly current: 1 | 2;
  /** How many steps are done. */
  readonly completedThrough: 0 | 1 | 2;
};

export function localSetupPosition(step: LocalSetupStep): LocalSetupPosition {
  switch (step) {
    case LocalSetupStep.Protect:
      return { current: 1, completedThrough: 0 };
    case LocalSetupStep.Storage:
    case LocalSetupStep.Vault:
      return { current: 2, completedThrough: 1 };
    case LocalSetupStep.Ready:
      return { current: 2, completedThrough: 2 };
  }
}
