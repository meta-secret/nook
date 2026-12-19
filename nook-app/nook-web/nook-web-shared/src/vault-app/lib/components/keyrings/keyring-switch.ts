import { err, ok } from "neverthrow";
import { DeviceProtectionStatus } from "$app-wasm";
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
} from "$lib/runtime/storage-failure";
import { KeyringLifecycleMutationOutcome } from "$lib/components/devices-access-dashboard-state";
import { KeyringSessionTransition } from "$lib/components/devices-access/keyring-session-transition";
import {
  KeyringJoinWaitKind,
  KeyringRecoveryKind,
} from "$lib/vault/keyring-join-wait";
import type { VaultState } from "$lib/vault.svelte";
import { DeviceProtectionActions } from "$lib/vault/device-protection.svelte";

export type KeyringSelection = {
  readonly keyringId: string;
  readonly transition?: {
    readonly current: () => boolean;
    readonly selected: () => void;
  };
};

export enum KeyringSwitchOutcome {
  /** The keyring is this browser's own and unlocked. */
  Unlocked = "unlocked",
  /** It became this browser's keyring but its passkey was not used. */
  Locked = "locked",
  /** Selection or initialization failed, or another transition owns the session. */
  Failed = "failed",
}

/**
 * "Use keyring" on a keyring card: make another keyring on this browser
 * the active one, end the current keyring's session, and unlock the new
 * one with its own passkey. The
 * keyrings page then shows it unlocked.
 */
export class KeyringSwitch {
  constructor(private readonly vault: VaultState) {}

  async select({
    keyringId,
    transition,
  }: KeyringSelection): Promise<KeyringSwitchOutcome> {
    const vault = this.vault;
    const activated = await vault.enqueueStorage(async () => {
      if (transition && !transition.current())
        return err(
          new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged),
        );
      const manager = vault.admitManager();
      if (manager.isErr()) return err(manager.error);
      try {
        await manager.value.activate_local_keyring(keyringId);
        return ok(KeyringLifecycleMutationOutcome.Activated);
      } catch (failure) {
        return err(new NativeVaultStorageFailure(failure));
      }
    });
    if (activated.isErr()) {
      vault.errorMsg = vault.t(activated.error.translationKey);
      return KeyringSwitchOutcome.Failed;
    }
    vault.deviceProtectionStatus = DeviceProtectionStatus.Loading;
    vault.deviceProtectionLockedStatus = DeviceProtectionStatus.Loading;
    // Native selection abandoned any staged key. A new-key ceremony has
    // its own adoption path and still needs the join that requested it.
    vault.keyringJoin = { kind: KeyringJoinWaitKind.Idle };
    vault.keyringRecovery = { kind: KeyringRecoveryKind.None };
    vault.keyringRecoveryOpen = false;
    const continuing = transition?.current();
    new KeyringSessionTransition(vault).clearPriorKeyring();
    vault.deviceId = "";
    vault.devicePublicKey = "";
    if (continuing) transition?.selected();
    const epoch = vault.sessionEpoch;
    const protection = await vault.enqueueStorage(async () => {
      const manager = vault.admitManager();
      if (manager.isErr()) return err(manager.error);
      try {
        return ok(await manager.value.device_protection_status());
      } catch (failure) {
        return err(new NativeVaultStorageFailure(failure));
      }
    });
    if (vault.sessionEpoch !== epoch) return KeyringSwitchOutcome.Failed;
    if (protection.isErr()) {
      vault.deviceProtectionStatus = DeviceProtectionStatus.Error;
      vault.deviceProtectionLockedStatus = DeviceProtectionStatus.Error;
      vault.errorMsg = vault.t(protection.error.translationKey);
      return KeyringSwitchOutcome.Failed;
    }
    vault.deviceProtectionStatus = protection.value;
    // A live session status must never become the fallback on a later lock.
    if (
      protection.value === DeviceProtectionStatus.Passkey ||
      protection.value === DeviceProtectionStatus.DevicePassphrase
    )
      vault.deviceProtectionLockedStatus = protection.value;
    else vault.deviceProtectionLockedStatus = DeviceProtectionStatus.Error;
    return KeyringSwitchOutcome.Locked;
  }

  async to(keyringId: string): Promise<KeyringSwitchOutcome> {
    // Reserve the switch before entering the queue. Two clicks must never
    // start two protection prompts or clear one another's session.
    const vault = this.vault;
    if (vault.keyringTransitionPending) return KeyringSwitchOutcome.Failed;
    vault.keyringTransitionPending = true;
    try {
      const selection: KeyringSelection = { keyringId };
      const activated = await this.select(selection);
      if (activated === KeyringSwitchOutcome.Failed) return activated;
      if (vault.deviceProtectionStatus === DeviceProtectionStatus.Passkey) {
        const keyringOnly: Parameters<
          DeviceProtectionActions["unlockDeviceProtection"]
        >[0] = { initializeSession: false };
        await new DeviceProtectionActions(vault).unlockDeviceProtection(
          keyringOnly,
        );
      }
      // A dismissed passkey is handled by the new keyring's card.
      if (!vault.deviceProtectionReady) return KeyringSwitchOutcome.Locked;
      return await this.loadProviders();
    } finally {
      vault.keyringTransitionPending = false;
    }
  }

  /** Load the now-unlocked keyring's sync providers, then its log: the
   * vaults and devices its card shows are its own. */
  async loadProviders(): Promise<KeyringSwitchOutcome> {
    const vault = this.vault;
    const providerLoad: Parameters<typeof vault.loadProviders>[0] = {
      ensureLocalRow: true,
    };
    const loaded = await vault.loadProviders(providerLoad);
    if (loaded.isErr()) {
      vault.errorMsg = vault.t(loaded.error.translationKey);
      return KeyringSwitchOutcome.Failed;
    }
    vault.applyActiveProviderCredentials();
    const read = await vault.keyringControl.loadSnapshot();
    if (read.isErr()) {
      vault.errorMsg = vault.t(read.error.translationKey);
      return KeyringSwitchOutcome.Failed;
    }
    return KeyringSwitchOutcome.Unlocked;
  }
}

/**
 * "Use keyring" and "Unlock" on the locked keyrings page. A locked
 * keyring shows only its local row, so its sync providers are read each
 * time its key is unlocked: after a reload as much as after a switch.
 */
export class LockedKeyringSwitch {
  constructor(private readonly vault: VaultState) {}

  async use(keyringId: string): Promise<void> {
    await new KeyringSwitch(this.vault).to(keyringId);
  }

  /** Read the unlocked keyring's providers and its log, whose devices
   * the protection checklist counts before any vault opens; a key still
   * locked reads none. */
  async loadProvidersOnceUnlocked(): Promise<void> {
    if (!this.vault.deviceProtectionReady) return;
    await new KeyringSwitch(this.vault).loadProviders();
  }
}
