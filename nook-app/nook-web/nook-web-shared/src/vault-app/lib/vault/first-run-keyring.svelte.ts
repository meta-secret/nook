import { err, ok } from "neverthrow";
import {
  DeviceMode,
  DeviceProtectionStatus,
  NookFirstRunIdentityPreparation,
  type NookVaultManager,
} from "$app-wasm";
import { I18N_KEYS } from "../../../generated/i18n-keys";
import {
  PasskeyDeviceProtection,
  type DeviceProtectionSetup,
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

export enum FirstRunKeyringStep {
  NameVault = "name-vault",
  CreatePasskey = "create-passkey",
}

interface SeparateKeyProtection {
  readonly manager: NookVaultManager;
  readonly preparation: Exclude<
    NookFirstRunIdentityPreparation,
    NookFirstRunIdentityPreparation.Ready
  >;
  readonly step: FirstRunKeyringStep;
}

enum SeparateProtectionKind {
  AwaitingConsent,
  Protected,
  Failed,
}

type SeparateProtection =
  | { readonly kind: SeparateProtectionKind.AwaitingConsent }
  | { readonly kind: SeparateProtectionKind.Protected }
  | {
      readonly kind: SeparateProtectionKind.Failed;
      readonly failure: PasskeyCeremonyFailure;
    };

type KeyringPreparationFailure = VaultStorageFailure | PasskeyCeremonyFailure;

/** Rust decides whether the unlocked key is reserved by a pending request.
 * Cancel staging while waiting for explicit consent to create a passkey. */
export class FirstRunKeyring {
  step = $state<FirstRunKeyringStep>(FirstRunKeyringStep.NameVault);
  private reloadProviders = false;
  current = () => false;
  constructor(private readonly vault: VaultState) {}

  async prepare(step = FirstRunKeyringStep.NameVault): Promise<boolean> {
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
      return await this.prepareCurrent(step);
    } finally {
      vault.isVerifying = false;
    }
  }

  private async protectSeparate({
    manager,
    preparation,
    step,
  }: SeparateKeyProtection): Promise<SeparateProtection> {
    const protection = new PasskeyDeviceProtection(manager);
    let ceremony: ReturnType<PasskeyDeviceProtection["setup"]>;
    switch (preparation) {
      case NookFirstRunIdentityPreparation.ProtectSeparateKey:
        ceremony = protection.protectSeparate();
        break;
      case NookFirstRunIdentityPreparation.RegisterSeparatePasskey: {
        switch (step) {
          case FirstRunKeyringStep.NameVault:
            return { kind: SeparateProtectionKind.AwaitingConsent };
          case FirstRunKeyringStep.CreatePasskey:
            break;
        }
        const setup: DeviceProtectionSetup = {
          passkeyLabel: this.vault.t(
            I18N_KEYS.DeviceProtectionPasskeyDefaultLabel,
          ),
          deviceMode: DeviceMode.AntiHacker,
        };
        ceremony = protection.setup(setup);
        break;
      }
    }
    return (await ceremony).match<SeparateProtection>(
      () => ({ kind: SeparateProtectionKind.Protected }),
      (failure) => ({ kind: SeparateProtectionKind.Failed, failure }),
    );
  }

  private async prepareCurrent(step: FirstRunKeyringStep): Promise<boolean> {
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
            this.step = FirstRunKeyringStep.NameVault;
            return ok(true);
          case NookFirstRunIdentityPreparation.ProtectSeparateKey:
          case NookFirstRunIdentityPreparation.RegisterSeparatePasskey:
            break;
        }
        const request: SeparateKeyProtection = { manager, preparation, step };
        const protectedKey = await this.protectSeparate(request);
        switch (protectedKey.kind) {
          case SeparateProtectionKind.Failed:
            return err(protectedKey.failure);
          case SeparateProtectionKind.AwaitingConsent:
            this.step = FirstRunKeyringStep.CreatePasskey;
            return ok(false);
          case SeparateProtectionKind.Protected:
            this.step = FirstRunKeyringStep.NameVault;
            staged = false;
            break;
        }
        if (!ownsSession()) return ok(false);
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
        return ok(proceed);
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
