import {
  connection_storage_mode,
  provider_draft_kind,
  provider_row_draft,
  provider_storage_mode,
  type NookStorageConnection,
  type ProviderSyncOrigin,
  type StorageMode,
  type StorageProvider,
} from "$app-wasm";
import { VaultStorageFailure } from "$lib/runtime/storage-failure";

/** A sync's origin and mount survive capture or propagation through the storage queue. */
export class ProviderSyncFailures {
  constructor(readonly origin: ProviderSyncOrigin) {}

  forRow(
    provider: StorageProvider,
  ): (cause: VaultStorageFailure) => VaultStorageFailure {
    const kind = provider_draft_kind(provider_row_draft(provider));
    return this.forProvider(provider_storage_mode(kind));
  }

  forConnection(
    connection: NookStorageConnection,
  ): (cause: VaultStorageFailure) => VaultStorageFailure {
    return this.forProvider(connection_storage_mode(connection));
  }

  private forProvider(
    provider: StorageMode,
  ): (cause: VaultStorageFailure) => VaultStorageFailure {
    return (cause) => {
      const request: ConstructorParameters<typeof VaultStorageFailure>[0] = {
        kind: cause.kind,
        failure: {
          kind: "flow",
          detail: {
            kind: "providerSync",
            detail: { provider, origin: this.origin, source: cause.failure },
          },
        },
      };
      return new VaultStorageFailure(request);
    };
  }
}
