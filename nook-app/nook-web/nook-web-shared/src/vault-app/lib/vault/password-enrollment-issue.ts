import {
  EnrollmentIssueFailure,
  EnrollmentIssueRejection,
  type EnrollmentCodeIssueResult,
} from "$lib/vault/enrollment-issue-failure";
import { NativeVaultStorageFailure } from "$lib/runtime/storage-failure";
import { err as storageErr, ok as storageOk, type Result } from "neverthrow";
import {
  VaultStorageFailure as StorageOperationFailure,
  VaultStorageFailureKind as StorageOperationFailureKind,
} from "$lib/runtime/storage-failure";

import {
  AuthorizedAccountsSource,
  authorizedAccountsClient,
} from "./authorized-accounts";
import { VaultState } from "$lib/vault.svelte";
import { isoTimestamp } from "$lib/nook";
import { browserLogRuntime } from "$lib/runtime/log";
import {
  NookEnrollmentIssueInput,
  type NookEnrollmentProvider,
  OnboardingType,
  enrollment_provider_for_architecture,
  enrollment_shared_provider_for_architecture,
  generate_id,
} from "$app-wasm";
import type { IssuedEnrollmentAccount } from "$lib/vault/state/session.svelte";
import type { StorageProvider } from "$lib/auth/providers";
import { provider_onboarding_type } from "$lib/vault/architecture-model";
import {
  SharedJoinerSelectionKind,
  SharedJoinerSelections,
  type SharedJoinerSelection,
} from "$lib/vault/shared-joiner-selection";
import {
  InviteProviderChoiceKind,
  type InviteProviderChoice,
} from "$lib/vault/invite-provider-choice";

enum StorageChainReadinessKind {
  Idle = "idle",
}

type StorageChainReadiness = {
  readonly kind: StorageChainReadinessKind.Idle;
};

type StorageChainReadinessResult = Result<
  StorageChainReadiness,
  StorageOperationFailure
>;

type StorageChainReadinessRace = {
  readonly promise: Promise<StorageChainReadinessResult>;
  readonly releaseLateValue: (readiness: StorageChainReadiness) => void;
};

type ProviderEventOutboxFlush = {
  readonly providerType: StorageProvider["provider"]["type"];
};

const log = browserLogRuntime.createLogger("keyring-enrollment");

export type EnrollmentCodeIssueRequest = {
  readonly passphrase: string;
  /** The providers the invite carries, in the inviter's order. */
  readonly providers: readonly InviteProviderChoice[];
};

type DriveInviteRequest = { readonly providerId: string };
type InviteRequest = EnrollmentCodeIssueRequest | DriveInviteRequest;
type DriveAccount = { readonly accessToken: string; readonly email: string };

type InviteProviderBuild = Result<
  NookEnrollmentProvider,
  EnrollmentIssueFailure | StorageOperationFailure
>;

enum VaultPublicationKind {
  CurrentVault = "currentVault",
  Keyring = "keyring",
}
type VaultPublication =
  | { kind: VaultPublicationKind.CurrentVault }
  | {
      kind: VaultPublicationKind.Keyring;
      keyringId: string;
      current: () => boolean;
    };
type PublicationTarget = {
  readonly publication: VaultPublication;
  readonly provider: StorageProvider;
};
type SharedInviteGrant = {
  readonly publication: VaultPublication;
  readonly provider: StorageProvider;
  readonly joiner: SharedJoinerSelection;
};

type InviteProviderSource = {
  readonly choice: InviteProviderChoice;
  readonly provider: StorageProvider;
};

export function enrollmentPassphraseReady(passphrase: string): boolean {
  return passphrase.trim().length >= 8;
}

/** Issues one-time codes that invite a new app into the current keyring. */
export class KeyringEnrollmentIssue {
  constructor(private readonly state: VaultState) {}

  issueEnrollmentCode(request: EnrollmentCodeIssueRequest) {
    return this.issue(request);
  }

  issueDriveInvite(providerId: string) {
    const request: DriveInviteRequest = { providerId };
    return this.issue(request);
  }

  private async issue(
    request: InviteRequest,
  ): Promise<EnrollmentCodeIssueResult> {
    const state = this.state;
    if (!state.hasManager) {
      return storageErr(
        new StorageOperationFailure(
          StorageOperationFailureKind.ManagerUnavailable,
        ),
      );
    }
    // `isInviteBusy` makes the periodic sync tick skip, but we still wait for
    // any already in-flight `&mut self` storage future before pushing the
    // keyring log, or wasm-bindgen's borrow detector trips.
    let choices: readonly InviteProviderChoice[] =
      "providers" in request ? request.providers : [];
    let drive: DriveAccount | false = false;
    const epoch = state.sessionEpoch;
    const scope = state.guidedKeyringInvite;
    const revision = ++state.enrollmentIssueRevision;
    const current = () =>
      state.sessionEpoch === epoch &&
      state.enrollmentIssueRevision === revision &&
      (!scope ||
        (scope === state.guidedKeyringInvite &&
          scope.phase === "ready" &&
          state.keyringControl.snapshot &&
          state.keyringControl.snapshot.keyringId === scope.keyringId &&
          choices.length === 1 &&
          choices[0]?.providerId === scope.mountId));
    const expired = () =>
      new StorageOperationFailure(
        StorageOperationFailureKind.GenerationChanged,
      );
    state.isInviteBusy = true;
    log.info("enrollment code issue started");
    try {
      // Wait for the queued wasm op to settle. We deliberately do NOT
      // `resetStorageChain()` on timeout: abandoning an in-flight `&mut self`
      // future leaves its IndexedDB transaction dangling, which surfaces later as
      // "database is not open" and poisons subsequent borrows. Surface a
      // retriable error instead.
      const storageChainReadiness: StorageChainReadiness = {
        kind: StorageChainReadinessKind.Idle,
      };
      const idleResult: StorageChainReadinessResult = storageOk(
        storageChainReadiness,
      );
      const waitForStorageRequest: StorageChainReadinessRace = {
        promise: state.waitForStorageChain().then(() => idleResult),
        releaseLateValue: () => {},
      };
      const idle = await state.raceStorageTimeout(waitForStorageRequest);
      if (idle.isErr()) return storageErr(idle.error);
      await new Promise((resolve) => setTimeout(resolve, 0));

      if ("providerId" in request) {
        if (
          state.sessionEpoch !== epoch ||
          state.enrollmentIssueRevision !== revision
        )
          return storageErr(expired());
        const mount = state.keyringControl.mounts.find(
          (row) => row.id === request.providerId,
        );
        if (
          mount?.provider.type !== "oauth-file" ||
          mount.provider.preset !== "google-drive"
        )
          return storageErr(
            new EnrollmentIssueFailure(
              EnrollmentIssueRejection.ProviderNotMount,
            ),
          );
        const access = await authorizedAccountsClient.access(mount.provider);
        if (access.isErr()) return storageErr(access.error);
        if (
          access.value.source !== AuthorizedAccountsSource.GoogleDrive ||
          !access.value.accountHint
        )
          return storageErr(
            new EnrollmentIssueFailure(
              EnrollmentIssueRejection.SharedIdentityRequired,
            ),
          );
        drive = {
          accessToken: access.value.accessToken,
          email: access.value.accountHint,
        };
        choices = [
          {
            kind: InviteProviderChoiceKind.Shared,
            providerId: mount.id,
            joiner: SharedJoinerSelections.selected(drive.email),
          },
        ];
      } else if (!enrollmentPassphraseReady(request.passphrase)) {
        return storageErr(
          new EnrollmentIssueFailure(
            EnrollmentIssueRejection.PassphraseTooShort,
          ),
        );
      }
      const keyring = state.keyringControl.snapshot;
      if (!keyring) {
        return storageErr(
          new EnrollmentIssueFailure(EnrollmentIssueRejection.ProviderNotMount),
        );
      }
      if (choices.length === 0) {
        return storageErr(
          new EnrollmentIssueFailure(EnrollmentIssueRejection.ProviderRequired),
        );
      }
      const sources: InviteProviderSource[] = [];
      for (const choice of choices) {
        const provider = state.keyringControl.mounts.find(
          (mount) => mount.id === choice.providerId,
        );
        if (!provider) {
          return storageErr(
            new EnrollmentIssueFailure(
              EnrollmentIssueRejection.ProviderNotMount,
            ),
          );
        }
        const source: InviteProviderSource = { choice, provider };
        sources.push(source);
      }
      // The joiner reads the keyring log from these mounts, so publish it first.
      if (!current()) return storageErr(expired());
      const published = scope
        ? await state.keyringControl.syncWithMounts(scope)
        : await state.keyringControl.syncWithMounts();
      if (published.isErr()) return storageErr(published.error);
      log.info("enrollment providers selected");
      const providers: NookEnrollmentProvider[] = [];
      for (const source of sources) {
        const publication: VaultPublication = scope
          ? {
              kind: VaultPublicationKind.Keyring,
              keyringId: scope.keyringId,
              current,
            }
          : { kind: VaultPublicationKind.CurrentVault };
        const request: InviteProviderSource & PublicationTarget = {
          ...source,
          publication,
        };
        const built = await this.inviteProvider(request);
        if (built.isErr()) {
          for (const provider of providers) provider.free();
          return storageErr(built.error);
        }
        providers.push(built.value);
      }
      log.info("enrollment provider payload prepared");
      if (!current()) {
        for (const provider of providers) provider.free();
        return storageErr(expired());
      }
      let payload: NookEnrollmentIssueInput;
      try {
        payload = NookEnrollmentIssueInput.for_keyring(
          providers,
          keyring.keyringId,
          keyring.keyringLabel,
          generate_id(),
          isoTimestamp(),
        );
      } catch (failure) {
        return storageErr(new NativeVaultStorageFailure(failure));
      }
      // The code carries a one-time invite and the keyring's vault DEKs,
      // so its holder joins without a member approving it.
      const target: Omit<
        Parameters<typeof state.keyringControl.issueInvite>[0],
        "passphrase"
      > = {
        ...(scope
          ? {
              guided: {
                keyringId: scope.keyringId,
                mountId: scope.mountId,
                current,
              },
            }
          : {}),
        input: payload,
      };
      let code: string;
      let passphrase: string;
      let cleanupWarning = false;
      try {
        if ("passphrase" in request) {
          passphrase = request.passphrase.trim();
          const invite: Parameters<typeof state.keyringControl.issueInvite>[0] =
            { ...target, passphrase };
          const issued = await state.keyringControl.issueInvite(invite);
          if (issued.isErr()) return storageErr(issued.error);
          code = issued.value;
        } else {
          if (!drive) return storageErr(expired());
          const invite: Parameters<
            typeof state.keyringControl.issueDriveInvite
          >[0] = {
            ...target,
            accessToken: drive.accessToken,
            current: () => {
              const selected = state.keyringControl.snapshot;
              return (
                current() &&
                selected !== false &&
                selected.keyringId === keyring.keyringId &&
                selected.standing === "member" &&
                state.keyringControl.mounts.some(
                  (mount) => mount.id === request.providerId,
                )
              );
            },
          };
          const issued = await state.keyringControl.issueDriveInvite(invite);
          if (issued.isErr()) return storageErr(issued.error);
          code = issued.value.code;
          passphrase = issued.value.passphrase;
          cleanupWarning = issued.value.cleanupWarning;
        }
      } finally {
        payload.free();
      }
      if (!current()) return storageErr(expired());
      const accounts: IssuedEnrollmentAccount[] = [];
      for (const { choice, provider } of sources) {
        if (
          provider.provider.type === "oauth-file" &&
          choice.kind === InviteProviderChoiceKind.Shared &&
          choice.joiner.kind === SharedJoinerSelectionKind.Selected
        ) {
          const account: IssuedEnrollmentAccount = {
            service: provider.provider.preset,
            email: choice.joiner.email,
          };
          accounts.push(account);
        }
      }
      state.issuedEnrollment = {
        code,
        passphrase,
        ...(drive ? { driveAccount: drive.email, cleanupWarning } : {}),
        accounts,
        providerIds: choices.map((choice) => choice.providerId),
      };
      log.info("enrollment code issued");
      return storageOk(code);
    } finally {
      state.isInviteBusy = false;
    }
  }

  /** One provider of the invite: a credential-free grant naming the picked
   * account for Google Drive and iCloud, or the provider with the key the
   * inviter chose for it. */
  private async inviteProvider({
    choice,
    provider,
    publication,
  }: InviteProviderSource & PublicationTarget): Promise<InviteProviderBuild> {
    const state = this.state;
    switch (provider.provider.type) {
      case "local":
        return storageErr(
          new EnrollmentIssueFailure(EnrollmentIssueRejection.LocalProvider),
        );
      case "local-folder":
        return storageErr(
          new EnrollmentIssueFailure(
            EnrollmentIssueRejection.LocalFolderProvider,
          ),
        );
      case "github":
      case "s3":
      case "oauth-file":
        break;
    }
    // Google Drive and iCloud invites name one of the provider's authorized
    // accounts and carry no provider credential; the account's access comes
    // from the provider's own sharing list.
    const usesSharedProviderGrant =
      provider_onboarding_type(provider, state.vaultArchitecture) ===
      OnboardingType.SharedProviderGrant;
    switch (choice.kind) {
      case InviteProviderChoiceKind.Personal:
        if (usesSharedProviderGrant)
          return storageErr(
            new EnrollmentIssueFailure(
              EnrollmentIssueRejection.SharedIdentityRequired,
            ),
          );
        try {
          return storageOk(
            enrollment_provider_for_architecture(
              provider,
              state.vaultArchitecture,
              choice.credential,
            ),
          );
        } catch (failure) {
          return storageErr(new NativeVaultStorageFailure(failure));
        }
      case InviteProviderChoiceKind.Shared: {
        if (!usesSharedProviderGrant)
          return storageErr(
            new EnrollmentIssueFailure(
              EnrollmentIssueRejection.ProviderNotMount,
            ),
          );
        const grant: SharedInviteGrant = {
          provider,
          joiner: choice.joiner,
          publication,
        };
        return this.sharedProvider(grant);
      }
    }
  }

  private async sharedProvider({
    provider,
    joiner,
    publication,
  }: SharedInviteGrant): Promise<InviteProviderBuild> {
    const state = this.state;
    switch (joiner.kind) {
      case SharedJoinerSelectionKind.None:
        return storageErr(
          new EnrollmentIssueFailure(
            EnrollmentIssueRejection.SharedIdentityRequired,
          ),
        );
      case SharedJoinerSelectionKind.Selected:
        break;
    }
    // The normal vault-backed request also publishes its vault's outbox.
    // The keyring-only route has already published its selected keyring mount.
    const target: PublicationTarget = { provider, publication };
    const flushed = await this.flushOpenVault(target);
    if (flushed.isErr()) return storageErr(flushed.error);
    try {
      return storageOk(
        enrollment_shared_provider_for_architecture(
          provider,
          state.vaultArchitecture,
          joiner.email,
        ),
      );
    } catch (failure) {
      return storageErr(new NativeVaultStorageFailure(failure));
    }
  }

  private flushOpenVault({ provider, publication }: PublicationTarget) {
    const state = this.state;
    const targetArgs: ReturnType<typeof state.providerWasmArgs> =
      state.providerWasmArgs(provider);
    return state.enqueueStorage(async () => {
      const admittedManager = state.admitManager();
      if (admittedManager.isErr()) return storageErr(admittedManager.error);
      try {
        const flush: ProviderEventOutboxFlush = {
          providerType: provider.provider.type,
        };
        if (publication.kind === VaultPublicationKind.Keyring) {
          if (!publication.current())
            return storageErr(
              new StorageOperationFailure(
                StorageOperationFailureKind.GenerationChanged,
              ),
            );
          const keyring = state.keyringControl.snapshot;
          const storeId = admittedManager.value.vaultStoreId;
          // Only publish a live vault owned by this exact keyring. With no
          // open native store an outbox scan would span unrelated local vaults.
          if (
            !state.isAuthenticated ||
            !storeId ||
            !keyring ||
            keyring.keyringId !== publication.keyringId ||
            !keyring.vaults.some(
              (entry) =>
                entry.storeId === storeId && entry.grantedToCurrentInstallation,
            )
          )
            return storageOk(flush);
        }
        await admittedManager.value.flush_event_outbox_for_provider(targetArgs);
        return storageOk(flush);
      } catch (nativeFailure) {
        return storageErr(new NativeVaultStorageFailure(nativeFailure));
      }
    });
  }
}
