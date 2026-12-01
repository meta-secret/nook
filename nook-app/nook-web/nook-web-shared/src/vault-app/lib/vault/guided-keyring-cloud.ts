import { err, type Result } from "neverthrow";
import {
  bind_google_drive_folder,
  existing_google_drive_vault_folder_id,
  type NookRemoteSource,
  type ProviderDraft,
} from "$app-wasm";
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
} from "$lib/runtime/storage-failure";
import type { VaultState } from "$lib/vault.svelte";
import {
  ProviderPersistenceActions,
  type ProviderSaveOutcome,
} from "./provider-persistence.svelte";

/** The identity admitted by Rust and the connection that listed it. */
export type AdmittedKeyringCloud = {
  readonly identityId: string;
  readonly source: NookRemoteSource;
  readonly draft: ProviderDraft;
  readonly current: () => boolean;
};

/** Seal only this identity's provider, resolving an existing Drive root
 * without creating one. A changed account or session cancels the save. */
export async function saveAdmittedKeyringCloud(
  vault: VaultState,
  { identityId, source, draft, current }: AdmittedKeyringCloud,
): Promise<Result<ProviderSaveOutcome, VaultStorageFailure>> {
  const changed = () =>
    err(new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged));
  if (!current()) return changed();
  try {
    if (source.kind === "googleDrive") {
      const folderId = await existing_google_drive_vault_folder_id(
        source.accessToken,
      );
      if (!current()) return changed();
      const binding: Parameters<typeof bind_google_drive_folder>[0] = {
        draft,
        folderId,
      };
      draft = bind_google_drive_folder(binding);
    }
    const persistence = new ProviderPersistenceActions(vault);
    const selected: NonNullable<
      Parameters<typeof persistence.saveProviderForAddedIdentity>[1]
    > = { draft, current, existing: false };
    return await persistence.saveProviderForAddedIdentity(identityId, selected);
  } catch (failure) {
    return err(new NativeVaultStorageFailure(failure));
  }
}
