import { err, ok, type Result } from "neverthrow";
import {
  VaultStorageFailure,
  VaultStorageFailureKind,
} from "$lib/runtime/storage-failure";
import type { GuidedKeyringInvite } from "../guided-keyring-invite";
import type { GuidedKeyringJoin } from "../keyring-join-wait";
import type { ProviderKind } from "$lib/auth/providers";
import type { JoinRequest, VaultMember } from "$lib/nook";
import {
  DeviceProtectionStatus,
  JoinEnrollmentState,
  type GoogleDriveAccess,
  type NookVaultManager,
  type OAuthFilePreset,
} from "$app-wasm";
export enum ManagerSessionKind {
  Unavailable = "unavailable",
  Available = "available",
}

export type ManagerSession =
  | { kind: ManagerSessionKind.Unavailable }
  | { kind: ManagerSessionKind.Available; manager: NookVaultManager };
export type IssuedEnrollmentAccount = {
  readonly service: OAuthFilePreset;
  readonly email: string;
};

/** Plaintext invitation details live only in this unlocked session. */
export type IssuedEnrollment = {
  readonly driveAccount?: string;
  readonly cleanupWarning?: boolean;
  readonly code: string;
  readonly passphrase: string;
  readonly providerIds: readonly string[];
  readonly accounts: readonly IssuedEnrollmentAccount[];
};

export enum ReceiverAccessSource {
  Invitation = "invitation",
  Backup = "backup",
}

/** The signed keyring and cloud opened by the receiver, before saving any vault. */
export type ReceivedVaultAccess = {
  readonly source: ReceiverAccessSource;
  readonly keyringId: string;
  readonly cloud: ProviderKind;
};

type PendingDriveInvite = {
  readonly code: string;
  readonly drive: GoogleDriveAccess;
};

export class VaultSessionState {
  private managerState = $state<ManagerSession>({
    kind: ManagerSessionKind.Unavailable,
  });
  get managerSession(): ManagerSession {
    return this.managerState;
  }
  get hasManager(): boolean {
    return this.managerState.kind === ManagerSessionKind.Available;
  }
  admitManager(): Result<NookVaultManager, VaultStorageFailure> {
    return this.managerState.kind === ManagerSessionKind.Available
      ? ok(this.managerState.manager)
      : err(
          new VaultStorageFailure(VaultStorageFailureKind.ManagerUnavailable),
        );
  }
  openManager(value: NookVaultManager): void {
    this.managerState = { kind: ManagerSessionKind.Available, manager: value };
  }
  clearManager(): void {
    this.managerState = { kind: ManagerSessionKind.Unavailable };
  }
  deviceProtectionStatus = $state<DeviceProtectionStatus>(
    DeviceProtectionStatus.Loading,
  );
  deviceProtectionLockedStatus = $state<DeviceProtectionStatus>(
    DeviceProtectionStatus.Passkey,
  );
  isAuthenticated = $state(false);
  sessionEpoch = $state(0);
  /** True when the login gate should explain that the last lock was due to idle timeout. */
  sessionExpiredByIdle = $state(false);

  deviceId = $state("");
  devicePublicKey = $state("");
  pendingJoins = $state<JoinRequest[]>([]);
  vaultMembers = $state<VaultMember[]>([]);
  joinEnrollmentPrompt = $state<JoinEnrollmentState>(JoinEnrollmentState.None);
  /**
   * True from the moment this device sends a join request until it unlocks.
   * Survives the join dialog being dismissed, so background sync can still
   * auto-connect when the approval lands.
   */
  awaitingJoinApproval = $state(false);

  /** A one-time invite code is being issued or joined; sync waits. */
  isInviteBusy = $state(false);
  /** Invalidates pending issuer work when the handoff ends. */
  enrollmentIssueRevision = 0;
  issuedEnrollment = $state.raw<IssuedEnrollment | false>(false);
  get enrollmentCode(): string {
    return this.issuedEnrollment ? this.issuedEnrollment.code : "";
  }
  /** Cancels in-flight receiver work when the invitation surface is left. */
  enrollmentJoinRevision = 0;
  /** Svelte teardown sees the previous reactive receipt. This synchronous
   * marker identifies just the saved join handing off to the receiver. */
  enrollmentHandoffRevision: number | false = false;
  guidedKeyringInvite = $state.raw<GuidedKeyringInvite | false>(false);
  guidedKeyringJoin = $state.raw<GuidedKeyringJoin | false>(false);
  receivedVaultAccess = $state.raw<ReceivedVaultAccess | false>(false);
  /** Only for this envelope, across the invited device's passkey ceremony. */
  pendingDriveInvite = $state.raw<PendingDriveInvite | false>(false);
  clearPendingDriveInvite(): void {
    if (!this.pendingDriveInvite) return;
    this.pendingDriveInvite = false;
    this.prefillEnrollmentCode = "";
    this.enrollmentFromUrlPending = false;
  }
  private enrollmentCodeDraft = $state("");
  get prefillEnrollmentCode(): string {
    return this.enrollmentCodeDraft;
  }
  set prefillEnrollmentCode(code: string) {
    if (this.pendingDriveInvite && this.pendingDriveInvite.code !== code)
      this.pendingDriveInvite = false;
    this.enrollmentCodeDraft = code;
  }
  enrollmentFromUrlPending = $state(false);
  loginEnrollmentCode = $state("");
}
