import { DeviceProtectionStatus } from "$app-wasm";
import { DeviceProtectionActions } from "./device-protection.svelte";
import type { VaultState } from "$lib/vault.svelte";
import { WorkspaceLocation, WorkspaceRoute } from "$lib/app/workspace-route";
import {
  KeyringSwitch,
  KeyringSwitchOutcome,
} from "$lib/components/keyrings/keyring-switch";
import { I18N_KEYS } from "../../../generated/i18n-keys";
import {
  saveCurrentKeyringCloud,
  type AdmittedKeyringCloud,
} from "./guided-keyring-cloud";

type Cloud = Pick<AdmittedKeyringCloud, "draft" | "source">;
type SelectedKeyring = {
  keyringId: string;
  label: string;
  cloud: Cloud;
  switchKeyring: boolean;
};
export enum GuidedKeyringInvitePhase {
  Opening = "opening",
  VerifyingPasskey = "verifyingPasskey",
  Connecting = "connecting",
  Preparing = "preparing",
  Unlock = "unlock",
  Failed = "failed",
  Ready = "ready",
}

export type GuidedKeyringInvite = {
  readonly phase: GuidedKeyringInvitePhase;
  readonly keyringId: string;
  readonly label: string;
  readonly mountId: string;
  readonly failure: string;
  readonly epoch: number;
  /** The inventory URL remains authoritative until navigation actually succeeds. */
  readonly origin: string | false;
  readonly cloud: Cloud | false;
  readonly switchKeyring: boolean;
  readonly restoreOnly: boolean;
};

/** A route can name a keyring and mount. Only the active, unlocked member
 * and its sealed mount can authorize an invitation after reloading. */
export class GuidedKeyringInviteActions {
  constructor(private readonly vault: VaultState) {}

  private current(step: GuidedKeyringInvite): boolean {
    return (
      this.vault.guidedKeyringInvite === step &&
      this.vault.sessionEpoch === step.epoch &&
      (step.origin === false
        ? this.matchesIntent(step)
        : window.location.href === step.origin)
    );
  }

  private matchesIntent(step: GuidedKeyringInvite): boolean {
    const intent = WorkspaceLocation.currentKeyringInvite();
    return Boolean(
      intent &&
      intent.keyringId === step.keyringId &&
      intent.mountId === step.mountId,
    );
  }

  async begin({
    keyringId,
    label,
    cloud,
    switchKeyring,
  }: SelectedKeyring): Promise<void> {
    const vault = this.vault;
    vault.clearEnrollmentCode();
    const step: GuidedKeyringInvite = {
      keyringId,
      label,
      cloud,
      restoreOnly: false,
      switchKeyring,
      mountId: "",
      epoch: vault.sessionEpoch,
      origin: window.location.href,
      phase: GuidedKeyringInvitePhase.Opening,
      failure: "",
    };
    vault.guidedKeyringInvite = step;
    await this.prepare(step);
  }

  async retry(): Promise<void> {
    const step = this.vault.guidedKeyringInvite;
    if (
      !step ||
      !this.current(step) ||
      (step.phase !== GuidedKeyringInvitePhase.Failed &&
        step.phase !== GuidedKeyringInvitePhase.Unlock)
    )
      return;
    const retry: GuidedKeyringInvite = {
      ...step,
      phase: step.mountId
        ? GuidedKeyringInvitePhase.Preparing
        : GuidedKeyringInvitePhase.Opening,
      failure: "",
    };
    this.vault.guidedKeyringInvite = retry;
    await this.prepare(retry);
  }

  private async prepare(initial: GuidedKeyringInvite): Promise<void> {
    const vault = this.vault;
    let step = initial;
    const current = () => this.current(step);
    const amend = (changes: Partial<GuidedKeyringInvite>) => {
      step = { ...step, ...changes };
      vault.guidedKeyringInvite = step;
    };
    const setPhase = (phase: GuidedKeyringInvitePhase) => {
      const update: Partial<GuidedKeyringInvite> = { phase };
      amend(update);
    };
    const fail = (failure: string) => {
      const update: Partial<GuidedKeyringInvite> = {
        phase: GuidedKeyringInvitePhase.Failed,
        failure,
      };
      if (current()) amend(update);
    };
    try {
      if (step.switchKeyring) {
        const selection: Parameters<KeyringSwitch["select"]>[0] = {
          keyringId: step.keyringId,
          transition: {
            current,
            selected: () => {
              const update: Partial<GuidedKeyringInvite> = {
                epoch: vault.sessionEpoch,
                switchKeyring: false,
              };
              amend(update);
            },
          },
        };
        const activated = await new KeyringSwitch(vault).select(selection);
        if (!current()) return;
        if (activated === KeyringSwitchOutcome.Failed) {
          fail(
            vault.errorMsg || vault.t(I18N_KEYS.ErrorsVaultConnectionFailed),
          );
          return;
        }
      }
      if (
        initial.switchKeyring &&
        vault.deviceProtectionStatus === DeviceProtectionStatus.Passkey
      ) {
        setPhase(GuidedKeyringInvitePhase.VerifyingPasskey);
        const request: Parameters<
          DeviceProtectionActions["unlockDeviceProtection"]
        >[0] = { initializeSession: false };
        await new DeviceProtectionActions(vault).unlockDeviceProtection(
          request,
        );
        if (!current()) return;
        if (vault.deviceProtectionReady)
          setPhase(GuidedKeyringInvitePhase.Opening);
      }
      if (!vault.deviceProtectionReady) {
        setPhase(GuidedKeyringInvitePhase.Unlock);
        return;
      }
      const load: Parameters<typeof vault.loadProviders>[0] = {
        ensureLocalRow: false,
        selectVault: false,
        current,
      };
      const providers = await vault.loadProviders(load);
      if (!current()) return;
      if (providers.isErr())
        return fail(vault.t(providers.error.translationKey));
      const checked = await vault.keyringControl.loadSnapshot(step.keyringId);
      if (!current()) return;
      if (checked.isErr()) return fail(vault.t(checked.error.translationKey));
      const member = vault.keyringControl.snapshot;
      if (
        !member ||
        member.keyringId !== step.keyringId ||
        member.standing !== "member"
      )
        return fail(vault.t(I18N_KEYS.ErrorsVaultConnectionFailed));
      if (!step.mountId && step.cloud) {
        const cloud = step.cloud;
        setPhase(GuidedKeyringInvitePhase.Connecting);
        const selection: AdmittedKeyringCloud = {
          vault,
          ...cloud,
          keyringId: step.keyringId,
          current,
        };
        const saved = await saveCurrentKeyringCloud(selection);
        if (!current()) return;
        if (saved.isErr()) return fail(vault.t(saved.error.translationKey));
        const update: Partial<GuidedKeyringInvite> = {
          mountId: saved.value,
          cloud: false,
        };
        amend(update);
      }
      if (step.origin !== false) {
        const location = WorkspaceLocation.keyringInvite(step);
        const navigated = location.navigate();
        if (navigated.isErr())
          return fail(vault.t(I18N_KEYS.CloudInventoryInviteNavigationFailed));
        if (
          vault.guidedKeyringInvite !== step ||
          vault.sessionEpoch !== step.epoch ||
          !this.matchesIntent(step)
        )
          return;
        const update: Partial<GuidedKeyringInvite> = { origin: false };
        amend(update);
      }
      if (!step.restoreOnly) {
        setPhase(GuidedKeyringInvitePhase.Preparing);
        const published = await vault.keyringControl.syncWithMounts(step);
        if (!current()) return;
        if (published.isErr())
          return fail(vault.t(published.error.translationKey));
      }
      const selected = vault.keyringControl.snapshot;
      if (
        !selected ||
        selected.keyringId !== step.keyringId ||
        selected.standing !== "member" ||
        !vault.keyringControl.mounts.some((mount) => mount.id === step.mountId)
      )
        return fail(vault.t(I18N_KEYS.ErrorsVaultConnectionFailed));
      vault.cancelAddProvider();
      vault.cancelProviderSetup();
      const update: Partial<GuidedKeyringInvite> = {
        phase: GuidedKeyringInvitePhase.Ready,
        label: selected.keyringLabel || step.label,
      };
      amend(update);
    } catch {
      fail(vault.t(I18N_KEYS.ErrorsVaultConnectionFailed));
    }
  }

  async restore(): Promise<void> {
    const vault = this.vault;
    const intent = WorkspaceLocation.currentKeyringInvite();
    const step = vault.guidedKeyringInvite;
    if (
      step &&
      ((step.origin !== false && window.location.href === step.origin) ||
        (intent &&
          step.mountId === intent.mountId &&
          step.keyringId === intent.keyringId))
    )
      return;
    if (step) {
      vault.clearEnrollmentCode();
      vault.guidedKeyringInvite = false;
    }
    if (!intent) return;
    const resumed: GuidedKeyringInvite = {
      ...intent,
      phase: GuidedKeyringInvitePhase.Preparing,
      label: "",
      failure: "",
      epoch: vault.sessionEpoch,
      origin: false,
      cloud: false,
      restoreOnly: true,
      switchKeyring: false,
    };
    vault.guidedKeyringInvite = resumed;
    await this.prepare(resumed);
  }

  leave(): void {
    this.vault.clearEnrollmentCode();
    this.vault.guidedKeyringInvite = false;
    new WorkspaceLocation(WorkspaceRoute.Keyrings).navigate();
  }

  /** Return to the cloud step the invite followed. */
  backToCloud(): void {
    this.vault.clearEnrollmentCode();
    this.vault.guidedKeyringInvite = false;
    WorkspaceLocation.cloudSetup.navigate();
  }
}
