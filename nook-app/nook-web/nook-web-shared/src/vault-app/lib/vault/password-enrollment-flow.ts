import { PaintOpportunity } from "$lib/runtime/paint-opportunity";
import { browserLogRuntime } from "$lib/runtime/log";
import { ReceiverAccessSource } from "$lib/vault/state/session.svelte";
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
} from "$lib/runtime/storage-failure";
import { err as storageErr, ok as storageOk, type Result } from "neverthrow";
import { EnrollmentGrantAccounts } from "$lib/vault/enrollment-grant-access";
import type { GoogleDriveAccess, NookStorageConnection } from "$app-wasm";
import { I18N_KEYS } from "../../../generated/i18n-keys";
import { VaultState } from "$lib/vault.svelte";
import { OAuthFailure, OAuthFailureKind } from "$lib/auth/oauth-failure";
import {
  findSharedGrantProvider,
  SharedStorageTargetKind,
  type SharedGrantProviderOutcome,
  type SharedStorageTarget,
} from "$lib/vault/password-enrollment";

import {
  JoinEnrollmentState,
  OnboardingType,
  ProviderFailureCode,
  apply_google_drive_sign_in,
  apply_icloud_sign_in,
  bind_icloud_share,
  decrypt_enrollment_payload,
  draft_storage_args,
  github_draft_with_token,
  provider_draft_gap_translation_key,
  provider_draft_kind,
  provider_draft_label,
  provider_row_draft,
  s3_draft_with_key,
  s3_provider_draft,
  type NookEnrollmentProvider,
  type ProviderDraft,
} from "$app-wasm";
import { iCloudOAuthSession } from "$lib/auth/icloud/oauth";
import { JoinICloudSignIn } from "$lib/vault/state/ui.svelte";
import {
  DraftDriveSignInKind,
  ProviderDraftReads,
  type OAuthProviderDraft,
} from "$lib/vault/provider-draft-reads";
import {
  InviteKeyKind,
  InviteKeyNeed,
  InviteKeyRequestKind,
  InviteKeyRequests,
  type InviteKeyAsk,
  type InviteKeyEntry,
  type InviteKeyProvider,
} from "$lib/vault/invite-join-keys";
import {
  ProviderPersistenceActions,
  ProviderSaveOutcome,
} from "$lib/vault/provider-persistence.svelte";

enum IdentityInviteJoinOutcome {
  Joined = "joined",
}

const log = browserLogRuntime.createLogger("invite-join");

/** Rust's loggable cause of a failure the app chose itself. */
const APP_FAILURE_CAUSE = "app";

/** Why an invite could not reach its provider: the chosen message and the
 * failure's loggable cause, `app` for one the app chose itself. */
class InviteJoinFailure {
  readonly cause: string = APP_FAILURE_CAUSE;

  constructor(readonly translationKey: string) {}
}

/** A native failure Rust classified: its message key and cause, never the
 * native message itself. */
class NativeInviteJoinFailure extends InviteJoinFailure {
  override readonly cause: string;

  constructor(classified: VaultStorageFailure) {
    super(classified.translationKey);
    this.cause = classified.cause;
  }
}

/** The join failure a caught native failure stands for. */
function nativeJoinFailure<NativeCause>(
  failure: NativeCause,
): InviteJoinFailure {
  return new NativeInviteJoinFailure(new NativeVaultStorageFailure(failure));
}

/** The join step a failure stopped at, named in the warning log. */
enum InviteJoinStep {
  Decrypt = "decrypt",
  Plan = "plan",
  Access = "access",
  Identity = "identity",
  Join = "join",
  SaveProvider = "save-provider",
  SaveOtherProviders = "save-other-providers",
  Follow = "follow",
}

type JoinFailure = { readonly translationKey: string; readonly cause: string };

/** What the warning log records about a failed join: no native message. */
type InviteJoinLogContext = {
  readonly step: InviteJoinStep;
  readonly cause: string;
  readonly message_key: string;
};

type InviteConnection = {
  readonly draft: ProviderDraft;
  readonly existing: boolean;
  readonly connection: NookStorageConnection;
};
type InviteStorageArgs = Result<InviteConnection, InviteJoinFailure>;
type InviteDraft = Pick<InviteConnection, "draft" | "existing">;
type GrantScope = {
  readonly current: () => boolean;
  readonly drive?: GoogleDriveAccess;
};
type InviteAccess = GrantScope & { readonly plan: InviteProviderPlan };
type GrantAccess = GrantScope & {
  readonly enrollmentProvider: NookEnrollmentProvider;
};

/** How one provider of a decrypted invite can serve this device. */
enum InviteProviderReadKind {
  /** It carries its key: a complete draft. */
  Ready = "ready",
  /** Its key is this device's to add. */
  AwaitingKey = "awaiting-key",
  /** A shared target this device signs in to. */
  Grant = "grant",
}

type InviteProviderRead =
  | {
      readonly kind: InviteProviderReadKind.Ready;
      readonly draft: ProviderDraft;
    }
  | {
      readonly kind: InviteProviderReadKind.AwaitingKey;
      readonly provider: InviteKeyProvider;
    }
  | {
      readonly kind: InviteProviderReadKind.Grant;
      readonly enrollmentProvider: NookEnrollmentProvider;
    };

type InviteProviderReading = {
  readonly enrollmentProvider: NookEnrollmentProvider;
  readonly index: number;
};

type InviteKeyCompletion = {
  readonly entry: InviteKeyEntry;
  readonly awaiting: readonly InviteKeyProvider[];
};

/** The providers an invite gives this device, sorted by what each needs. */
type InviteProviderPlan = {
  /** Complete drafts: the ones that carry a key, then the keyed ones. */
  readonly complete: readonly ProviderDraft[];
  readonly awaiting: readonly InviteKeyProvider[];
  readonly grants: readonly NookEnrollmentProvider[];
};

type InvitePlanRequest = {
  readonly providers: readonly NookEnrollmentProvider[];
  readonly keys: readonly InviteKeyEntry[];
};

type InviteDraftCompletion = Result<ProviderDraft, InviteJoinFailure>;

type OAuthGrantJoin = Omit<SharedGrantJoin, "saved">;

type SharedGrantJoin = GrantAccess & {
  readonly enrollmentProvider: NookEnrollmentProvider;
  readonly grant: OAuthProviderDraft;
  readonly saved: SharedGrantProviderOutcome;
};

export type EnrollmentCodeConnection = {
  readonly code: string;
  readonly password: string;
  readonly drive?: GoogleDriveAccess;
  /** Keys typed on the join screen for providers whose key this device
   * adds; none before the screen asks. */
  readonly keys: readonly InviteKeyEntry[];
};

export { IdentityEnrollmentIssue } from "$lib/vault/password-enrollment-issue";

/** Owns browser orchestration for one password enrollment flow context. */
export class PasswordEnrollmentActions {
  constructor(private readonly state: VaultState) {}

  clearEnrollmentCode() {
    const state = this.state;
    state.enrollmentIssueRevision += 1;
    state.issuedEnrollment = false;
  }

  /** How one provider of the invite serves this device. */
  private readInviteProvider({
    enrollmentProvider,
    index,
  }: InviteProviderReading): Result<InviteProviderRead, InviteJoinFailure> {
    if (
      enrollmentProvider.onboardingType === OnboardingType.SharedProviderGrant
    ) {
      const grant: InviteProviderRead = {
        kind: InviteProviderReadKind.Grant,
        enrollmentProvider,
      };
      return storageOk(grant);
    }
    switch (enrollmentProvider.type.type) {
      case "local":
      case "local-folder":
        // A local provider cannot carry an identity to another app.
        return storageErr(
          new InviteJoinFailure(I18N_KEYS.IdentityControlJoinLocalProvider),
        );
      case "github":
      case "s3":
      case "oauth-file":
        break;
    }
    let draft: ProviderDraft;
    try {
      draft = enrollmentProvider.provider_draft();
    } catch (failure) {
      return storageErr(nativeJoinFailure(failure));
    }
    const connection = draft_storage_args(draft);
    switch (connection.state) {
      case "ready": {
        const ready: InviteProviderRead = {
          kind: InviteProviderReadKind.Ready,
          draft,
        };
        return storageOk(ready);
      }
      case "incomplete":
        break;
    }
    const awaiting = (kind: InviteKeyKind): InviteProviderRead => ({
      kind: InviteProviderReadKind.AwaitingKey,
      provider: { index, kind, label: provider_draft_label(draft), draft },
    });
    switch (connection.gap) {
      case "s3Key":
        return storageOk(awaiting(InviteKeyKind.S3));
      case "githubToken":
        return storageOk(awaiting(InviteKeyKind.Github));
      case "localFolder":
      case "oauthSignIn":
      case "sharedTarget":
      case "s3Connection":
        return storageErr(
          new InviteJoinFailure(
            provider_draft_gap_translation_key(connection.gap),
          ),
        );
    }
  }

  /** Every provider of the invite, read, with the keys typed for it. */
  private inviteProviderPlan({
    providers,
    keys,
  }: InvitePlanRequest): Result<InviteProviderPlan, InviteJoinFailure> {
    const ready: ProviderDraft[] = [];
    const awaiting: InviteKeyProvider[] = [];
    const grants: NookEnrollmentProvider[] = [];
    for (const [index, enrollmentProvider] of providers.entries()) {
      const reading: InviteProviderReading = { enrollmentProvider, index };
      const read = this.readInviteProvider(reading);
      if (read.isErr()) return storageErr(read.error);
      switch (read.value.kind) {
        case InviteProviderReadKind.Ready:
          ready.push(read.value.draft);
          break;
        case InviteProviderReadKind.AwaitingKey:
          awaiting.push(read.value.provider);
          break;
        case InviteProviderReadKind.Grant:
          grants.push(read.value.enrollmentProvider);
          break;
      }
    }
    const keyed: ProviderDraft[] = [];
    for (const entry of keys.filter((typed) =>
      InviteKeyRequests.typed(typed),
    )) {
      const completion: InviteKeyCompletion = { entry, awaiting };
      const completed = this.completeInviteKey(completion);
      if (completed.isErr()) return storageErr(completed.error);
      keyed.push(completed.value);
    }
    const plan: InviteProviderPlan = {
      complete: [...ready, ...keyed],
      awaiting,
      grants,
    };
    return storageOk(plan);
  }

  /** The complete draft a key typed on the join screen makes, validated by
   * Rust as the setup forms validate theirs. */
  private completeInviteKey({
    entry,
    awaiting,
  }: InviteKeyCompletion): InviteDraftCompletion {
    const provider = awaiting.find(
      (candidate) => candidate.index === entry.index,
    );
    if (!provider)
      return storageErr(
        new InviteJoinFailure(I18N_KEYS.ErrorsVaultSelectionFailed),
      );
    try {
      switch (entry.kind) {
        case InviteKeyKind.Github:
          return storageOk(
            github_draft_with_token(provider.draft, entry.token),
          );
        case InviteKeyKind.S3: {
          const key: Parameters<typeof s3_draft_with_key>[1] = {
            accessKeyId: entry.accessKeyId,
            secretAccessKey: entry.secretAccessKey,
          };
          const validation = s3_draft_with_key(provider.draft, key);
          switch (validation.state) {
            case "valid":
              return storageOk(s3_provider_draft(validation.configuration));
            case "invalid": {
              const [first] = validation.fields;
              return storageErr(
                new InviteJoinFailure(
                  first
                    ? first.errorKey
                    : I18N_KEYS.ErrorsValidationS3AccessKeyIdRequired,
                ),
              );
            }
          }
        }
      }
    } catch (failure) {
      return storageErr(nativeJoinFailure(failure));
    }
  }

  /** The connection an invite joins through: a provider it has a key for, or
   * else a shared target the joiner signs in to. */
  private async inviteStorageArgs({
    plan,
    current,
    drive,
  }: InviteAccess): Promise<InviteStorageArgs> {
    const [draft] = plan.complete;
    if (draft) {
      const ready: InviteDraft = { draft, existing: false };
      return this.draftArgs(ready);
    }
    const [enrollmentProvider] = plan.grants;
    if (enrollmentProvider) {
      const request: GrantAccess = {
        enrollmentProvider,
        current,
        ...(drive ? { drive } : {}),
      };
      return this.joinSharedGrant(request);
    }
    return storageErr(new InviteJoinFailure(I18N_KEYS.JoinKeysRequired));
  }

  /** Every other provider the invite gave with its key is saved beside the
   * one the join went through. */
  private async saveOtherInviteProviders({
    plan,
    current,
  }: InviteAccess): ReturnType<
    ProviderPersistenceActions["saveInvitedProvider"]
  > {
    const persistence = new ProviderPersistenceActions(this.state);
    const others = plan.complete.slice(1);
    for (const draft of others) {
      if (!current())
        return storageErr(
          new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged),
        );
      const save: Parameters<typeof persistence.saveInvitedProvider>[0] = {
        draft,
        current,
      };
      const saved = await persistence.saveInvitedProvider(save);
      if (saved.isErr()) return saved;
    }
    return storageOk(ProviderSaveOutcome.Saved);
  }

  private draftArgs({ draft, existing }: InviteDraft): InviteStorageArgs {
    const connection = draft_storage_args(draft);
    switch (connection.state) {
      case "ready": {
        const result: InviteConnection = {
          connection: connection.connection,
          draft,
          existing,
        };
        return storageOk(result);
      }
      case "incomplete":
        return storageErr(
          new InviteJoinFailure(
            provider_draft_gap_translation_key(connection.gap),
          ),
        );
    }
  }

  /** A shared grant names a target the joiner reaches with its own sign-in,
   * or through a saved row of that target. */
  private async joinSharedGrant({
    enrollmentProvider,
    drive,
    current,
  }: GrantAccess): Promise<InviteStorageArgs> {
    let grant: ProviderDraft;
    try {
      grant = enrollmentProvider.provider_draft();
    } catch (failure) {
      return storageErr(nativeJoinFailure(failure));
    }
    switch (grant.type) {
      case "oauth-file": {
        const join: OAuthGrantJoin = {
          current,
          enrollmentProvider,
          grant,
          ...(drive ? { drive } : {}),
        };
        return this.joinOAuthGrant(join);
      }
      case "local":
      case "local-folder":
      case "github":
      case "s3":
        return storageErr(
          new InviteJoinFailure(I18N_KEYS.ErrorsVaultSelectionFailed),
        );
    }
  }

  private async joinOAuthGrant({
    current,
    drive,
    enrollmentProvider,
    grant,
  }: OAuthGrantJoin): Promise<InviteStorageArgs> {
    const state = this.state;
    const providerLoadOptions: Parameters<typeof state.loadProviders>[0] = {
      ensureLocalRow: false,
      current,
    };
    const loaded = await state.loadProviders(providerLoadOptions);
    if (!current()) return this.interruptedGrant();
    if (loaded.isErr())
      return storageErr(new InviteJoinFailure(loaded.error.translationKey));
    const target: SharedStorageTarget = {
      kind: SharedStorageTargetKind.Bound,
      storageTargetId: enrollmentProvider.sharedStorageTargetId,
    };
    const findSharedGrantProviderArgs: Parameters<
      typeof findSharedGrantProvider
    >[0] = {
      providers: state.providers,
      preset: grant.preset,
      target,
    };
    const join: SharedGrantJoin = {
      current,
      enrollmentProvider,
      grant,
      saved: findSharedGrantProvider(findSharedGrantProviderArgs),
      ...(drive ? { drive } : {}),
    };
    switch (grant.preset) {
      case "google-drive":
        return this.joinDriveGrant(join);
      case "icloud":
        return this.joinICloudGrant(join);
    }
  }

  private async joinDriveGrant({
    current,
    enrollmentProvider,
    grant,
    saved,
    drive,
  }: SharedGrantJoin): Promise<InviteStorageArgs> {
    const base =
      saved.kind === "existing" ? provider_row_draft(saved.provider) : grant;
    const signIn = ProviderDraftReads.driveSignIn(base);
    const access =
      drive || (signIn.kind === DraftDriveSignInKind.SignedIn && signIn.access);
    if (!access)
      return storageErr(
        new InviteJoinFailure(I18N_KEYS.ProviderSetupSignInWithGoogle),
      );
    const verification: Parameters<typeof EnrollmentGrantAccounts.drive>[0] = {
      invited: enrollmentProvider.sharedJoinerIdentity,
      authorization: access.authorization,
    };
    const checked = await EnrollmentGrantAccounts.drive(verification);
    if (!current()) return this.interruptedGrant();
    if (checked.isErr())
      return storageErr(new InviteJoinFailure(checked.error.translationKey));
    const signInRequest: Parameters<typeof apply_google_drive_sign_in>[0] = {
      draft: base,
      access: checked.value,
    };
    let draft: ProviderDraft;
    try {
      draft = apply_google_drive_sign_in(signInRequest);
    } catch {
      return storageErr(
        new InviteJoinFailure(
          new OAuthFailure(OAuthFailureKind.GoogleInvalidConfiguration)
            .translationKey,
        ),
      );
    }
    const ready: InviteDraft = { draft, existing: saved.kind === "existing" };
    return this.draftArgs(ready);
  }

  /** iCloud joins through a saved row's sign-in or a new one, then accepts
   * the share the invite names. */
  private async joinICloudGrant({
    current,
    enrollmentProvider,
    grant,
    saved,
  }: SharedGrantJoin): Promise<InviteStorageArgs> {
    const state = this.state;
    const base =
      saved.kind === "existing" ? provider_row_draft(saved.provider) : grant;
    const access = await iCloudOAuthSession.currentEnrollmentAccess();
    if (!current()) return this.interruptedGrant();
    if (access.isErr()) {
      state.joinICloudSignIn = JoinICloudSignIn.Needed;
      return storageErr(new InviteJoinFailure(access.error.translationKey));
    }
    const check: Parameters<typeof EnrollmentGrantAccounts.verify>[0] = {
      invited: enrollmentProvider.sharedJoinerIdentity,
      email:
        access.value.account.state === "email"
          ? access.value.account.email
          : "",
    };
    const verified = EnrollmentGrantAccounts.verify(check);
    if (verified.isErr()) {
      state.joinICloudSignIn = JoinICloudSignIn.Needed;
      return storageErr(new InviteJoinFailure(verified.error.translationKey));
    }
    state.joinICloudSignIn = JoinICloudSignIn.NotNeeded;
    const acceptance: Exclude<
      Parameters<typeof iCloudOAuthSession.acceptICloudSharedVault>[0],
      string
    > = {
      shareReference: enrollmentProvider.sharedStorageTargetId,
      token: access.value.webAuthToken,
      current,
    };
    const accepted =
      await iCloudOAuthSession.acceptICloudSharedVault(acceptance);
    if (!current()) return this.interruptedGrant();
    if (!iCloudOAuthSession.enrollmentTokenCurrent(access.value.webAuthToken))
      return storageErr(
        new InviteJoinFailure(I18N_KEYS.ProviderSetupIcloudSharedSignInFirst),
      );
    if (accepted.isErr())
      return storageErr(new InviteJoinFailure(accepted.error.translationKey));
    let draft: ProviderDraft;
    try {
      const signInRequest: Parameters<typeof apply_icloud_sign_in>[0] = {
        draft: base,
        access: access.value,
      };
      const binding: Parameters<typeof bind_icloud_share>[0] = {
        draft: apply_icloud_sign_in(signInRequest),
        shareTarget: accepted.value.storageTargetId,
      };
      draft = bind_icloud_share(binding);
    } catch {
      return storageErr(
        new InviteJoinFailure(
          new OAuthFailure(OAuthFailureKind.InvalidConfiguration)
            .translationKey,
        ),
      );
    }
    const ready: InviteDraft = { draft, existing: saved.kind === "existing" };
    return this.draftArgs(ready);
  }

  private interruptedGrant(): InviteStorageArgs {
    return storageErr(
      new InviteJoinFailure(
        I18N_KEYS.ErrorsValidationLocalDataChangedInAnotherTab,
      ),
    );
  }

  /** Show a join failure at `step` and log its step and cause, never its
   * message. */
  private failAt(step: InviteJoinStep): (failure: JoinFailure) => void {
    return (failure) => {
      const context: InviteJoinLogContext = {
        step,
        cause: failure.cause,
        message_key: failure.translationKey,
      };
      const warning: Parameters<typeof log.warnWithContext>[0] = {
        message: "invite join failed",
        serializedContext: JSON.stringify(context),
      };
      log.warnWithContext(warning);
      this.state.errorMsg = this.state.t(failure.translationKey);
    };
  }

  async connectWithEnrollmentCode({
    code,
    password,
    keys,
    drive,
  }: EnrollmentCodeConnection): Promise<void> {
    const state = this.state;
    if (!state.hasManager) {
      state.errorMsg = state.t(I18N_KEYS.ErrorsEngineUnavailable);
      return;
    }
    state.errorMsg = "";
    state.dismissSuccess();
    if (state.isInviteBusy || !state.deviceProtectionReady) return;
    const sessionEpoch = state.sessionEpoch;
    const revision = state.enrollmentJoinRevision;
    const current = (): boolean =>
      state.sessionEpoch === sessionEpoch &&
      state.enrollmentJoinRevision === revision &&
      state.deviceProtectionReady;
    state.isVerifying = true;
    state.isInviteBusy = true;
    try {
      await PaintOpportunity.next();
      if (!current()) return;
      let payload: ReturnType<typeof decrypt_enrollment_payload>;
      try {
        payload = decrypt_enrollment_payload(code, password);
      } catch (failure) {
        this.failAt(InviteJoinStep.Decrypt)(nativeJoinFailure(failure));
        return;
      }
      try {
        const enrollmentProviders = payload.providers;
        try {
          const entryId = payload.entryId.trim();
          const unlockPassword = password.trim();
          if (!entryId) {
            state.errorMsg = state.t(I18N_KEYS.ErrorsVaultSelectionFailed);
            return;
          }
          if (!unlockPassword) {
            state.errorMsg = state.t(I18N_KEYS.ErrorsInvitePassphraseRequired);
            return;
          }

          const planRequest: InvitePlanRequest = {
            providers: enrollmentProviders,
            keys,
          };
          const planned = this.inviteProviderPlan(planRequest);
          if (planned.isErr()) {
            this.failAt(InviteJoinStep.Plan)(planned.error);
            return;
          }
          const plan = planned.value;
          // A provider whose key this device adds asks for it first, with
          // its location shown, in one form per provider.
          const keyAsk: InviteKeyAsk = {
            request: state.inviteKeyRequest,
            code,
          };
          if (plan.awaiting.length > 0 && !InviteKeyRequests.asked(keyAsk)) {
            state.inviteKeyRequest = {
              kind: InviteKeyRequestKind.Asked,
              code,
              need:
                plan.complete.length + plan.grants.length > 0
                  ? InviteKeyNeed.Optional
                  : InviteKeyNeed.AtLeastOne,
              providers: plan.awaiting,
            };
            return;
          }
          const accessRequest: InviteAccess = {
            plan,
            current,
            ...(drive ? { drive } : {}),
          };
          const storageArgs = await this.inviteStorageArgs(accessRequest);
          if (!current()) return;
          if (storageArgs.isErr()) {
            this.failAt(InviteJoinStep.Access)(storageArgs.error);
            return;
          }
          const enrollmentStorageArgs = storageArgs.value.connection;

          const identityInitialization = await state.initDeviceIdentity();
          if (!current()) return;
          if (identityInitialization.isErr()) {
            this.failAt(InviteJoinStep.Identity)(identityInitialization.error);
            return;
          }

          const identityId = payload.identityId;
          const identityLabel = payload.identityLabel;
          const joined = await state.enqueueStorage(async () => {
            if (!current()) {
              return storageErr(
                new VaultStorageFailure(
                  VaultStorageFailureKind.GenerationChanged,
                ),
              );
            }
            const admittedManager = state.admitManager();
            if (admittedManager.isErr())
              return storageErr(admittedManager.error);
            try {
              await admittedManager.value.bind_local_identity_to_invitation(
                identityId,
                identityLabel,
              );
              if (!current())
                return storageErr(
                  new VaultStorageFailure(
                    VaultStorageFailureKind.GenerationChanged,
                  ),
                );
              await admittedManager.value.join_identity_with_invite(
                code,
                password,
                enrollmentStorageArgs,
              );
              return storageOk(IdentityInviteJoinOutcome.Joined);
            } catch (nativeFailure) {
              return storageErr(new NativeVaultStorageFailure(nativeFailure));
            }
          });
          if (!current()) return;
          if (joined.isErr()) {
            if (
              joined.error instanceof NativeVaultStorageFailure &&
              (joined.error.code === ProviderFailureCode.InviteExpired ||
                joined.error.code === ProviderFailureCode.InviteAlreadyUsed)
            ) {
              // The signed invitation is terminal. Drop its phrase and grant controls.
              state.inviteKeyRequest = InviteKeyRequests.NONE;
              state.prefillEnrollmentCode = "";
              state.loginEnrollmentCode = "";
              state.enrollmentFromUrlPending = true;
            }
            this.failAt(InviteJoinStep.Join)(joined.error);
            return;
          }
          const cloud = provider_draft_kind(storageArgs.value.draft);
          // The mount the join went through becomes this app's identity mount.
          const persistence = new ProviderPersistenceActions(state);
          const save: NonNullable<
            Parameters<typeof persistence.ensureProviderSaved>[0]
          > = {
            draft: storageArgs.value.draft,
            existing: storageArgs.value.existing,
            current,
          };
          const savedProvider = await persistence.ensureProviderSaved(save);
          if (!current()) return;
          if (savedProvider.isErr()) {
            this.failAt(InviteJoinStep.SaveProvider)(savedProvider.error);
            return;
          }
          const savedOthers =
            await this.saveOtherInviteProviders(accessRequest);
          if (!current()) return;
          if (savedOthers.isErr()) {
            this.failAt(InviteJoinStep.SaveOtherProviders)(savedOthers.error);
            return;
          }
          state.receivedVaultAccess = {
            source: ReceiverAccessSource.Invitation,
            identityId,
            cloud,
          };
          state.inviteKeyRequest = InviteKeyRequests.NONE;
          state.joinEnrollmentPrompt = JoinEnrollmentState.None;
          state.loginEnrollmentCode = "";
          state.prefillEnrollmentCode = "";
          state.enrollmentFromUrlPending = false;
          const followed =
            await state.identityControl.followInviteJoin(identityLabel);
          if (current() && followed.isErr()) {
            this.failAt(InviteJoinStep.Follow)(followed.error);
          }
        } finally {
          for (const enrollmentProvider of enrollmentProviders)
            enrollmentProvider.free();
        }
      } finally {
        payload.free();
      }
    } finally {
      state.isInviteBusy = false;
      state.isVerifying = false;
    }
  }
}
