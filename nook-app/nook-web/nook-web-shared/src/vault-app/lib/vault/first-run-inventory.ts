import { err, ok, type Result } from "neverthrow";
import {
  list_s3_vaults,
  type FailureReport,
  type NookRemoteSource,
  type S3Connection,
} from "$app-wasm";
import { browserLogRuntime } from "$lib/runtime/log";
import { OperationFailure } from "$lib/runtime/storage-failure";
import type { VaultState } from "$lib/vault.svelte";
import { VaultOAuthActions } from "$lib/vault/oauth";
import {
  listedVaults,
  type ListedVaults,
} from "$lib/components/provider-vaults/drive-vault-inventory";
import { I18N_KEYS } from "../../../generated/i18n-keys";

/** Where first run lists keyrings from: the signed-in Google account, or an
 * S3 location, which is staged only once it lists. */
export type FirstRunProviderSource = Extract<
  NookRemoteSource,
  { accessToken: string } | { configuration: S3Connection }
>;

export enum ProviderInventoryAction {
  List = "list",
  CreateRepository = "createRepository",
}

export interface ProviderInventoryWarning {
  readonly provider: NookRemoteSource["kind"];
  readonly action: ProviderInventoryAction;
  readonly report: FailureReport;
}

/** Share only the provider kind with the log. The source itself contains credentials. */
export class ProviderInventoryDiagnostics {
  private static readonly log =
    browserLogRuntime.createLogger("provider-inventory");

  static record(warning: ProviderInventoryWarning): void {
    const request: Parameters<
      typeof ProviderInventoryDiagnostics.log.warnWithContext
    >[0] = {
      message: "provider inventory failed",
      serializedContext: JSON.stringify(warning),
    };
    ProviderInventoryDiagnostics.log.warnWithContext(request);
  }
}

export enum FirstRunInventoryKind {
  Loading = "loading",
  Loaded = "loaded",
  Failed = "failed",
}

/** One read of the sync provider's keyrings. */
export type FirstRunVaultRead =
  | {
      readonly kind: FirstRunInventoryKind.Loaded;
      readonly listing: ListedVaults;
    }
  | {
      readonly kind: FirstRunInventoryKind.Failed;
      /** Why, in the user's words: a message key Rust or the step picked. */
      readonly failure: string;
    };

/** What the Sync step knows about the sync provider's keyrings. */
export type FirstRunInventory =
  { readonly kind: FirstRunInventoryKind.Loading } | FirstRunVaultRead;

/** Read the staged account without saving or connecting it. */
export class FirstRunInventoryReader {
  constructor(private readonly vault: VaultState) {}

  async read(
    source: FirstRunProviderSource,
  ): Promise<Result<ListedVaults, FailureReport>> {
    switch (source.kind) {
      case "googleDrive": {
        const listed = await new VaultOAuthActions(
          this.vault,
        ).listGoogleDriveVaults();
        return listed
          .map(listedVaults)
          .mapErr((failure) =>
            failure.report(I18N_KEYS.ProviderSetupGoogleVaultsListFailed),
          );
      }
      case "s3":
        try {
          const listing = await list_s3_vaults(
            source.configuration,
            this.vault.deviceId,
          );
          return ok(listing);
        } catch (cause) {
          return err(
            OperationFailure.caught(cause).report(
              I18N_KEYS.ProviderSetupS3ListFailed,
            ),
          );
        }
    }
  }
}
