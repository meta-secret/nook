import { err, ok } from "neverthrow";
import {
  DeviceProtectionStatus,
  NookFirstRunIdentityPreparation,
} from "$app-wasm";
import { I18N_KEYS } from "../../../generated/i18n-keys";
import {
  PasskeyDeviceProtection,
  type PasskeyCeremonyFailure,
} from "$lib/auth/passkey-device-protection";
import { IdentitySessionTransition } from "$lib/components/devices-access/identity-session-transition";
import {
  IdentityJoinWaitKind,
  KeyringRecoveryKind,
} from "./identity-join-wait";
import { LoginSetupKind } from "./state/provider.svelte";
import { FirstRunStage } from "./state/ui.svelte";
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
} from "$lib/runtime/storage-failure";
import type { VaultState } from "$lib/vault.svelte";

type KeyringPreparationFailure = VaultStorageFailure | PasskeyCeremonyFailure;

/** Rust decides whether the unlocked key is reserved by a pending request. */
export class FirstRunKeyring {
  private reloadProviders = false;
  current = () => false;
  constructor(private readonly vault: VaultState) {}

  async prepare(): Promise<boolean> {
    const vault = this.vault;
    if (
      vault.isVerifying ||
      !vault.deviceProtectionReady ||
      vault.isAuthenticated
    )
      return false;
    vault.isVerifying = true;
    vault.dismissError();
    try {
      return await this.prepareCurrent();
    } finally {
      vault.isVerifying = false;
    }
  }

  private async prepareCurrent(): Promise<boolean> {
    const vault = this.vault;
    let epoch = vault.sessionEpoch;
    const stage = vault.firstRun;
    let device = vault.deviceId;
    let draft = vault.providerDraft;
    const locationAtEntry = window.location.href;
    const ownsSession = () =>
      vault.sessionEpoch === epoch &&
      vault.deviceId === device &&
      vault.deviceProtectionReady &&
      !vault.isAuthenticated;
    const current = () =>
      ownsSession() &&
      vault.firstRun === stage &&
      vault.providerDraft === draft &&
      window.location.href === locationAtEntry;
    this.current = current;
    const result = await vault.enqueueStorage<
      boolean,
      KeyringPreparationFailure
    >(async () => {
      if (!current())
        return err(
          new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged),
        );
      const admitted = vault.admitManager();
      if (admitted.isErr()) return err(admitted.error);
      const manager = admitted.value;
      let staged = false;
      try {
        const preparation = await manager.prepare_first_run_identity(
          vault.t(I18N_KEYS.FirstRunNamePlaceholder),
        );
        staged = preparation !== NookFirstRunIdentityPreparation.Ready;
        if (!current()) return ok(false);
        switch (preparation) {
          case NookFirstRunIdentityPreparation.Ready:
            return ok(true);
          case NookFirstRunIdentityPreparation.ProtectSeparateKey:
            break;
        }
        const protectedKey = await new PasskeyDeviceProtection(
          manager,
        ).protectSeparate();
        return protectedKey.map(() => {
          staged = false;
          if (!ownsSession()) return false;
          // Native adoption is committed, even if navigation invalidated the
          // submission during the ceremony. Retire reads from the old epoch.
          const proceed = current();
          const setup = vault.loginSetup;
          const adding = vault.addProviderOpen;
          const section = vault.workspaceSection;
          vault.identityJoin = { kind: IdentityJoinWaitKind.Idle };
          vault.keyringRecovery = { kind: KeyringRecoveryKind.None };
          vault.keyringRecoveryOpen = false;
          new IdentitySessionTransition(vault).clearPriorIdentity();
          vault.workspaceSection = section;
          vault.deviceProtectionLockedStatus = DeviceProtectionStatus.Passkey;
          vault.deviceId = manager.device_id;
          vault.devicePublicKey = manager.device_public_key;
          if (
            proceed &&
            stage === FirstRunStage.Discover &&
            setup.kind === LoginSetupKind.Active
          ) {
            vault.activateLoginSetup(setup.providerKind);
            vault.addProviderOpen = adding;
            vault.stageProviderDraft(draft);
          }
          epoch = vault.sessionEpoch;
          device = vault.deviceId;
          draft = vault.providerDraft;
          this.reloadProviders = true;
          return proceed;
        });
      } catch (failure) {
        return err(new NativeVaultStorageFailure(failure));
      } finally {
        if (staged) manager.cancel_local_identity_creation();
      }
    });
    if (result.isErr()) {
      if (current()) vault.errorMsg = vault.t(result.error.translationKey);
      return false;
    }
    if (!result.value || !current()) return false;
    if (this.reloadProviders) {
      const request: Parameters<typeof vault.loadProviders>[0] = {
        ensureLocalRow: true,
        selectVault: false,
        current,
      };
      const loaded = await vault.loadProviders(request);
      if (!current()) return false;
      if (loaded.isErr()) {
        vault.errorMsg = vault.t(loaded.error.translationKey);
        return false;
      }
      this.reloadProviders = false;
    }
    return current();
  }
}
