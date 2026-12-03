import { err, ok, type Result } from "neverthrow";
import {
  bind_google_drive_folder,
  apply_provider_save_policy,
  new_provider_save_setup,
  find_duplicate_sync_provider,
  NookProviderSaveOutcomeState,
  type ProviderSaveRequest,
  type AuthProvidersSnapshot,
  existing_google_drive_vault_folder_id,
  type NookRemoteSource,
  type ProviderDraft,
} from "$app-wasm";
import {
  NativeVaultStorageFailure,
  ProviderDraftIncompleteFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
} from "$lib/runtime/storage-failure";
import { generate_id, isoTimestamp } from "$lib/nook";
import {
  unselectedVaultScope,
  unscopedProviderVault,
} from "$lib/auth/providers";
import type { VaultState } from "$lib/vault.svelte";
import {
  ProviderPersistenceActions,
  type ProviderSaveOutcome,
} from "./provider-persistence.svelte";

/** The identity admitted by Rust and the connection that listed it. */
export type AdmittedKeyringCloud = {
  readonly vault: VaultState;
  readonly identityId: string;
  readonly source: NookRemoteSource;
  readonly draft: ProviderDraft;
  readonly current: () => boolean;
};

/** Seal only this identity's provider, resolving an existing Drive root
 * without creating one. A changed account or session cancels the save. */
export async function saveAdmittedKeyringCloud({
  vault,
  identityId,
  source,
  draft,
  current,
}: AdmittedKeyringCloud): Promise<
  Result<ProviderSaveOutcome, VaultStorageFailure>
> {
  const changed = () =>
    err(new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged));
  if (!current()) return changed();
  try {
    const listed: ListedCloud = { draft, source };
    const bound = await bindListedCloud(listed);
    if (!current()) return changed();
    const persistence = new ProviderPersistenceActions(vault);
    const request: Parameters<
      typeof persistence.saveProviderForAddedIdentity
    >[0] = {
      identityId,
      selection: { draft: bound, current, existing: false },
    };
    return await persistence.saveProviderForAddedIdentity(request);
  } catch (failure) {
    return err(new NativeVaultStorageFailure(failure));
  }
}

type ListedCloud = Pick<AdmittedKeyringCloud, "draft" | "source">;

async function bindListedCloud({
  draft,
  source,
}: ListedCloud): Promise<ProviderDraft> {
  if (source.kind !== "googleDrive") return draft;
  const folderId = await existing_google_drive_vault_folder_id(
    source.accessToken,
  );
  const binding: Parameters<typeof bind_google_drive_folder>[0] = {
    draft,
    folderId,
  };
  return bind_google_drive_folder(binding);
}

/** Bind the selected cloud beside every existing mount under the active member's key. */
export async function saveCurrentKeyringCloud({
  vault,
  draft,
  source,
  current,
}: AdmittedKeyringCloud): Promise<Result<string, VaultStorageFailure>> {
  const changed = () =>
    new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged);
  try {
    if (!current()) return err(changed());
    const listed: ListedCloud = { draft, source };
    const bound = await bindListedCloud(listed);
    if (!current()) return err(changed());
    const request: ProviderSaveRequest = {
      snapshot: { providers: [], activeVaultStoreId: unselectedVaultScope() },
      providerStoreId: unscopedProviderVault(),
      setup: new_provider_save_setup(),
      draft: bound,
      newProviderId: generate_id(),
      createdAt: isoTimestamp(),
      duplicates: "reject",
    };
    const outcome = apply_provider_save_policy(request);
    try {
      if (outcome.state === NookProviderSaveOutcomeState.Incomplete)
        return err(new ProviderDraftIncompleteFailure(outcome.gap));
      const row = outcome.snapshot.providers.find(
        (provider) => provider.id === request.newProviderId,
      );
      if (!row) return err(changed());
      let mountId = row.id;
      const saved = await vault.updateStoredProviders(({ snapshot }) => {
        if (!current()) return err(changed());
        const existing = find_duplicate_sync_provider(snapshot, row);
        if (existing.state === "duplicate") {
          mountId = existing.provider.id;
          // Let Rust merge a refreshed OAuth authorization into the saved row;
          // service-owned keys, siblings, and the selected vault remain intact.
          const merge: ProviderSaveRequest = {
            ...request,
            snapshot: {
              providers: [existing.provider],
              activeVaultStoreId: unselectedVaultScope(),
            },
            duplicates: "keepExisting",
          };
          const merged = apply_provider_save_policy(merge);
          try {
            const updated = merged.snapshot.providers.find(
              (provider) => provider.id === mountId,
            );
            if (!updated) return err(changed());
            const updatedSnapshot: AuthProvidersSnapshot = {
              ...snapshot,
              providers: snapshot.providers.map((provider) =>
                provider.id === mountId ? updated : provider,
              ),
            };
            return ok(updatedSnapshot);
          } finally {
            merged.free();
          }
        }
        const addedSnapshot: AuthProvidersSnapshot = {
          ...snapshot,
          providers: [...snapshot.providers, row],
        };
        return ok(addedSnapshot);
      });
      return saved.map(() => mountId);
    } finally {
      outcome.free();
    }
  } catch (failure) {
    return err(new NativeVaultStorageFailure(failure));
  }
}
