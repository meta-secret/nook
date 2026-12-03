import { err, ok, type Result } from "neverthrow";
import type { AuthProvidersSnapshot, NookVaultManager } from "$app-wasm";
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
} from "$lib/runtime/storage-failure";
import { ProviderPersistenceOutcome } from "$lib/vault/providers.svelte";
import { ActiveVaultKind } from "$lib/vault/state/provider.svelte";
import type { VaultState } from "$lib/vault.svelte";

type StoredProviderSnapshot = {
  readonly snapshot: AuthProvidersSnapshot;
  readonly manager: NookVaultManager;
};

export type ProviderSnapshotUpdate<Failure> = (
  stored: StoredProviderSnapshot,
) => Result<AuthProvidersSnapshot, Failure>;

/** Read the sealed rows, apply one Rust projection, and publish the result
 * under the same storage lock. The next writer observes this commit. */
export class ProviderRowUpdate {
  constructor(private readonly vault: VaultState) {}

  async apply<Failure>(
    update: ProviderSnapshotUpdate<Failure>,
  ): Promise<
    Result<ProviderPersistenceOutcome, VaultStorageFailure | Failure>
  > {
    const vault = this.vault;
    const epoch = vault.sessionEpoch;
    const scope = (): string =>
      vault.activeVault.kind === ActiveVaultKind.Open
        ? vault.activeVault.storeId
        : "";
    const storeId = scope();
    const current = (): boolean =>
      vault.sessionEpoch === epoch && scope() === storeId;
    const changed = () =>
      new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged);
    return vault.enqueueProviderWrite<
      ProviderPersistenceOutcome,
      VaultStorageFailure | Failure
    >(async () => {
      if (!current()) return err(changed());
      const manager = vault.admitManager();
      if (manager.isErr()) return err(manager.error);
      try {
        const snapshot = await manager.value.load_auth_providers_snapshot();
        if (!current()) return err(changed());
        const input: Parameters<typeof update>[0] = {
          snapshot,
          manager: manager.value,
        };
        const next = update(input);
        if (next.isErr()) return err(next.error);
        await manager.value.save_auth_providers_snapshot(next.value);
        if (!current()) return err(changed());
        vault.providers = next.value.providers;
        return ok(ProviderPersistenceOutcome.Persisted);
      } catch (failure) {
        return err(new NativeVaultStorageFailure(failure));
      }
    });
  }
}
