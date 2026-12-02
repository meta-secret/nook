import { err, ok } from "neverthrow";
import { DeviceProtectionStatus } from "$app-wasm";
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
} from "$lib/runtime/storage-failure";
import { IdentityLifecycleMutationOutcome } from "$lib/components/devices-access-dashboard-state";
import { IdentitySessionTransition } from "$lib/components/devices-access/identity-session-transition";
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
  /** Nothing changed; the failure is on `vault.errorMsg`. */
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
    // Ordinary identity cards retain their access gate; the guided handoff
    // owns its own status surface and must not change another gate's lifetime.
    if (!transition) vault.identityTransitionPending = true;
    vault.deviceProtectionStatus = DeviceProtectionStatus.Loading;
    const continuing = transition?.current();
    new IdentitySessionTransition(vault).clearPriorIdentity();
    vault.deviceId = "";
    vault.devicePublicKey = "";
    if (continuing) transition?.selected();
    const manager = vault.admitManager();
    if (manager.isErr()) {
      if (!transition) vault.identityTransitionPending = false;
      vault.errorMsg = vault.t(manager.error.translationKey);
      return IdentitySwitchOutcome.Failed;
    }
    const epoch = vault.sessionEpoch;
    try {
      const status = await manager.value.device_protection_status();
      if (vault.sessionEpoch !== epoch) return IdentitySwitchOutcome.Failed;
      vault.deviceProtectionStatus = status;
    } catch (failure) {
      if (vault.sessionEpoch !== epoch) return IdentitySwitchOutcome.Failed;
      if (!transition) vault.identityTransitionPending = false;
      vault.errorMsg = vault.t(
        new NativeVaultStorageFailure(failure).translationKey,
      );
      return IdentitySwitchOutcome.Failed;
    }
    return IdentitySwitchOutcome.Locked;
  }

  async to(identityId: string): Promise<IdentitySwitchOutcome> {
    const vault = this.vault;
    const selection: IdentitySelection = { identityId };
    const activated = await this.select(selection);
    if (activated === IdentitySwitchOutcome.Failed) return activated;
    // A PIN-protected identity is unlocked from its card's PIN field.
    if (vault.deviceProtectionStatus !== DeviceProtectionStatus.Pin) {
      const identityOnly: Parameters<
        DeviceProtectionActions["unlockDeviceProtection"]
      >[0] = { initializeSession: false };
      await new DeviceProtectionActions(vault).unlockDeviceProtection(
        identityOnly,
      );
    }
    // Its providers are read with its key; a locked identity (a PIN, or a
    // passkey prompt that was dismissed) loads them when it is unlocked.
    if (!vault.deviceProtectionReady) {
      vault.identityTransitionPending = false;
      return IdentitySwitchOutcome.Locked;
    }
    const outcome = await this.loadProviders();
    vault.identityTransitionPending = false;
    return outcome;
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
