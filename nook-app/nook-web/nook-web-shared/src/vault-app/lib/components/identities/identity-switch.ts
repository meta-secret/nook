import { err, ok } from "neverthrow";
import { DeviceProtectionStatus } from "$app-wasm";
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
} from "$lib/runtime/storage-failure";
import { IdentityLifecycleMutationOutcome } from "$lib/components/devices-access-dashboard-state";
import { IdentitySessionTransition } from "$lib/components/devices-access/identity-session-transition";
import {
  IdentityJoinWaitKind,
  KeyringRecoveryKind,
} from "$lib/vault/identity-join-wait";
import type { VaultState } from "$lib/vault.svelte";
import { DeviceProtectionActions } from "$lib/vault/device-protection.svelte";

export type IdentitySelection = {
  readonly identityId: string;
  readonly transition?: {
    readonly current: () => boolean;
    readonly selected: () => void;
  };
};

export enum IdentitySwitchOutcome {
  /** The identity is this browser's own and unlocked. */
  Unlocked = "unlocked",
  /** It became this browser's identity but its passkey was not used. */
  Locked = "locked",
  /** Selection or initialization failed, or another transition owns the session. */
  Failed = "failed",
}

/**
 * "Use identity" on an identity card: make another identity on this browser
 * the active one, end the current identity's session, and unlock the new
 * one with its own passkey (a PIN identity unlocks from its card). The
 * identities page then shows it unlocked.
 */
export class IdentitySwitch {
  constructor(private readonly vault: VaultState) {}

  async select({
    identityId,
    transition,
  }: IdentitySelection): Promise<IdentitySwitchOutcome> {
    const vault = this.vault;
    const activated = await vault.enqueueStorage(async () => {
      if (transition && !transition.current())
        return err(
          new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged),
        );
      const manager = vault.admitManager();
      if (manager.isErr()) return err(manager.error);
      try {
        await manager.value.activate_local_identity(identityId);
        return ok(IdentityLifecycleMutationOutcome.Activated);
      } catch (failure) {
        return err(new NativeVaultStorageFailure(failure));
      }
    });
    if (activated.isErr()) {
      vault.errorMsg = vault.t(activated.error.translationKey);
      return IdentitySwitchOutcome.Failed;
    }
    vault.deviceProtectionStatus = DeviceProtectionStatus.Loading;
    vault.deviceProtectionLockedStatus = DeviceProtectionStatus.Loading;
    // Native selection abandoned any staged key. A new-key ceremony has
    // its own adoption path and still needs the join that requested it.
    vault.identityJoin = { kind: IdentityJoinWaitKind.Idle };
    vault.keyringRecovery = { kind: KeyringRecoveryKind.None };
    vault.keyringRecoveryOpen = false;
    const continuing = transition?.current();
    new IdentitySessionTransition(vault).clearPriorIdentity();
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
    if (vault.sessionEpoch !== epoch) return IdentitySwitchOutcome.Failed;
    if (protection.isErr()) {
      vault.deviceProtectionStatus = DeviceProtectionStatus.Error;
      vault.deviceProtectionLockedStatus = DeviceProtectionStatus.Error;
      vault.errorMsg = vault.t(protection.error.translationKey);
      return IdentitySwitchOutcome.Failed;
    }
    vault.deviceProtectionStatus = protection.value;
    // A live session status must never become the fallback on a later lock.
    if (
      protection.value === DeviceProtectionStatus.Pin ||
      protection.value === DeviceProtectionStatus.Passkey
    )
      vault.deviceProtectionLockedStatus = protection.value;
    else vault.deviceProtectionLockedStatus = DeviceProtectionStatus.Error;
    return IdentitySwitchOutcome.Locked;
  }

  async to(identityId: string): Promise<IdentitySwitchOutcome> {
    // Reserve the switch before entering the queue. Two clicks must never
    // start two protection prompts or clear one another's session.
    const vault = this.vault;
    if (vault.identityTransitionPending) return IdentitySwitchOutcome.Failed;
    vault.identityTransitionPending = true;
    try {
      const selection: IdentitySelection = { identityId };
      const activated = await this.select(selection);
      if (activated === IdentitySwitchOutcome.Failed) return activated;
      if (vault.deviceProtectionStatus === DeviceProtectionStatus.Passkey) {
        const identityOnly: Parameters<
          DeviceProtectionActions["unlockDeviceProtection"]
        >[0] = { initializeSession: false };
        await new DeviceProtectionActions(vault).unlockDeviceProtection(
          identityOnly,
        );
      }
      // A PIN or dismissed passkey is handled by the new keyring's card.
      if (!vault.deviceProtectionReady) return IdentitySwitchOutcome.Locked;
      return await this.loadProviders();
    } finally {
      vault.identityTransitionPending = false;
    }
  }

  /** Load the now-unlocked identity's sync providers, then its log: the
   * vaults and devices its card shows are its own, with a passkey as with
   * a PIN. */
  async loadProviders(): Promise<IdentitySwitchOutcome> {
    const vault = this.vault;
    const providerLoad: Parameters<typeof vault.loadProviders>[0] = {
      ensureLocalRow: true,
    };
    const loaded = await vault.loadProviders(providerLoad);
    if (loaded.isErr()) {
      vault.errorMsg = vault.t(loaded.error.translationKey);
      return IdentitySwitchOutcome.Failed;
    }
    vault.applyActiveProviderCredentials();
    const read = await vault.identityControl.loadSnapshot();
    if (read.isErr()) {
      vault.errorMsg = vault.t(read.error.translationKey);
      return IdentitySwitchOutcome.Failed;
    }
    return IdentitySwitchOutcome.Unlocked;
  }
}

/**
 * "Use identity" and "Unlock" on the locked identities page. A locked
 * identity shows only its local row, so its sync providers are read each
 * time its key is unlocked: after a reload as much as after a switch.
 */
export class LockedIdentitySwitch {
  constructor(private readonly vault: VaultState) {}

  async use(identityId: string): Promise<void> {
    await new IdentitySwitch(this.vault).to(identityId);
  }

  /** Read the unlocked identity's providers and its log, whose devices
   * the protection checklist counts before any vault opens; a key still
   * locked reads none. */
  async loadProvidersOnceUnlocked(): Promise<void> {
    if (!this.vault.deviceProtectionReady) return;
    await new IdentitySwitch(this.vault).loadProviders();
  }
}
