import type { IdentityActionScope } from "./identity-plan-actions";
import { GuidedKeyringJoinPhase } from "./identity-join-wait";
import { IdentityDirectoryLoader } from "$lib/components/identities/identity-directory-loader.svelte";
import type { VaultState } from "$lib/vault.svelte";
import { I18N_KEYS } from "../../../generated/i18n-keys";
import { saveAdmittedKeyringCloud } from "./guided-keyring-cloud";
import {
  IdentityJoinPurpose,
  IdentityJoinWaitKind,
  KeyringRecoveryKind,
  type GuidedKeyringJoin,
  type WaitingIdentityJoin,
} from "./identity-join-wait";
import {
  IdentityJoinActions,
  IdentityJoinAsked,
  IdentityPlanFailureKind,
} from "./identity-plan-actions";
import { WorkspaceSection } from "./state/ui.svelte";

/** The protected key adopted from a guided inventory request owns its
 * continuation. The original vault and its provider list are separate. */
export class GuidedKeyringJoinActions {
  constructor(private readonly vault: VaultState) {}

  current(step: GuidedKeyringJoin): boolean {
    const vault = this.vault;
    return (
      vault.guidedKeyringJoin === step &&
      vault.deviceProtectionReady &&
      vault.sessionEpoch === step.epoch &&
      vault.deviceId === step.deviceId
    );
  }

  async begin(wait: WaitingIdentityJoin): Promise<void> {
    const vault = this.vault;
    const { join } = wait;
    if (!join.guidedDraft || join.source.kind !== "remote") return;
    vault.identityJoin = { kind: IdentityJoinWaitKind.Idle };
    const step: GuidedKeyringJoin = {
      join,
      source: join.source.source,
      draft: join.guidedDraft,
      deviceId: vault.deviceId,
      epoch: vault.sessionEpoch,
      purpose: wait.purpose,
      phase: GuidedKeyringJoinPhase.Request,
    };
    vault.guidedKeyringJoin = step;
    await this.request(step);
  }

  async request(step: GuidedKeyringJoin): Promise<void> {
    if (!this.current(step) || step.phase !== GuidedKeyringJoinPhase.Request)
      return;
    const vault = this.vault;
    const sending: GuidedKeyringJoin = {
      ...step,
      phase: GuidedKeyringJoinPhase.Sending,
    };
    vault.guidedKeyringJoin = sending;
    vault.dismissError();
    const scope: IdentityActionScope = {
      vault,
      current: () => this.current(sending),
    };
    const joins = new IdentityJoinActions(scope);
    const asked =
      step.purpose === IdentityJoinPurpose.Ask
        ? await joins.ask(step.join)
        : await joins.recover(step.join);
    if (!this.current(sending)) return;
    if (asked.isErr()) {
      vault.guidedKeyringJoin = step;
      vault.errorMsg = asked.error.message(vault);
      return;
    }
    switch (asked.value) {
      case IdentityJoinAsked.Requested:
        vault.guidedKeyringJoin = {
          ...step,
          phase: GuidedKeyringJoinPhase.Waiting,
        };
        return;
      case IdentityJoinAsked.RecoveryWordsNext:
        vault.keyringRecovery = { kind: KeyringRecoveryKind.None };
        vault.guidedKeyringJoin = {
          ...step,
          phase: GuidedKeyringJoinPhase.Words,
        };
        return;
      case IdentityJoinAsked.WaitsForNewKey:
        vault
          .admitManager()
          .map((manager) => manager.cancel_local_identity_creation());
        break;
      case IdentityJoinAsked.WaitsForDevice:
        break;
    }
    vault.guidedKeyringJoin = step;
    vault.errorMsg = vault.t(I18N_KEYS.ErrorsIdentityJoinPasskeyLocked);
  }

  async check(step: GuidedKeyringJoin): Promise<void> {
    if (!this.current(step) || step.phase !== GuidedKeyringJoinPhase.Waiting)
      return;
    const vault = this.vault;
    vault.dismissError();
    const scope: IdentityActionScope = {
      vault,
      current: () => this.current(step),
    };
    const result = await new IdentityJoinActions(scope).admit(step.join);
    if (!this.current(step)) return;
    if (result.isErr()) {
      vault.errorMsg = result.error.message(vault);
      if (result.error.kind === IdentityPlanFailureKind.JoinDenied)
        vault.guidedKeyringJoin = {
          ...step,
          phase: GuidedKeyringJoinPhase.Denied,
        };
      return;
    }
    await this.admitted(step);
  }

  /** The signed approval or accepted words are already committed. A retry
   * only seals the original cloud credentials to this admitted identity. */
  async admitted(step: GuidedKeyringJoin): Promise<boolean> {
    if (!this.current(step)) return false;
    const admitted: GuidedKeyringJoin = {
      ...step,
      phase: GuidedKeyringJoinPhase.Admitted,
    };
    this.vault.guidedKeyringJoin = admitted;
    return this.save(admitted);
  }

  async save(step: GuidedKeyringJoin): Promise<boolean> {
    if (!this.current(step) || step.phase !== GuidedKeyringJoinPhase.Admitted)
      return false;
    const vault = this.vault;
    const saving: GuidedKeyringJoin = {
      ...step,
      phase: GuidedKeyringJoinPhase.Saving,
    };
    vault.guidedKeyringJoin = saving;
    vault.dismissError();
    const selected: Parameters<typeof saveAdmittedKeyringCloud>[0] = {
      vault: this.vault,
      source: step.source,
      draft: step.draft,
      identityId: step.join.identityId,
      current: () => this.current(saving),
    };
    const saved = await saveAdmittedKeyringCloud(selected);
    if (!this.current(saving)) return false;
    if (saved.isErr()) {
      vault.guidedKeyringJoin = step;
      vault.errorMsg = vault.t(saved.error.translationKey);
      return false;
    }
    const providerLoad: Parameters<typeof vault.loadProviders>[0] = {
      ensureLocalRow: false,
      current: () => this.current(saving),
    };
    const loaded = await vault.loadProviders(providerLoad);
    if (!this.current(saving)) return false;
    await new IdentityDirectoryLoader(vault).reload();
    if (!this.current(saving)) return false;
    this.leave();
    if (loaded.isErr()) vault.errorMsg = vault.t(loaded.error.translationKey);
    return true;
  }

  leave(): void {
    this.vault.guidedKeyringJoin = false;
    this.vault.dismissError();
    this.vault.openSection(WorkspaceSection.Identities);
  }
}
