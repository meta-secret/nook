import {
  NativeVaultStorageFailure,
  OperationFailure,
  type VaultStorageFailure,
} from "$lib/runtime/storage-failure";
import {
  VaultManagerStartup,
  VaultEngineFailure,
} from "$lib/runtime/wasm-bootstrap";
import { err, ok, type Result } from "neverthrow";
import { Effect } from "effect";
import type { NookStorageConnection } from "$app-wasm";
import type {
  NookFailure,
  NookImportResult,
  NookJoinRequest,
  PasswordGenerationOptions,
  NookSecretListItem,
  NookSecretRecord,
  NookVaultManager,
  NookVaultStatusBatch,
  NookVaultStatusReceiver,
  NookVaultMember,
  NookVaultSyncResult,
} from "$app-wasm";
import {
  authenticator_setup_key_changed,
  default_password_generation_options,
  generate_id,
  configured_vault_application,
  NookSecretFormFields,
  SecretType,
  build_secret_yaml,
  generate_password,
  generate_secret_id,
  VaultAccessStatus,
} from "$app-wasm";
import { browserLogRuntime, type SerializedLogContext } from "$lib/runtime/log";

export type {
  NookImportResult,
  NookJoinRequest as JoinRequest,
  PasswordGenerationOptions,
  NookSecretListItem,
  NookSecretRecord,
  NookVaultManager,
  NookVaultMember as VaultMember,
  NookVaultSyncResult,
  NookSecretFormFields,
};
export {
  authenticator_setup_key_changed,
  default_password_generation_options,
  generate_id,
  generate_password,
  generate_secret_id,
  SecretType,
  VaultAccessStatus,
};

export type AuthenticatorCodeView = {
  code: string;
  secondsRemaining: number;
  period: number;
  expiresAtUnixSeconds: number;
};

export enum PasskeyNameKind {
  /** Empty or repeating another shown field; the row does not apply. */
  Repeated = "repeated",
  Distinct = "distinct",
}

export type PasskeyNameView =
  | { readonly kind: PasskeyNameKind.Repeated }
  | { readonly kind: PasskeyNameKind.Distinct; readonly text: string };

/** Public passkey facts for the detail panel; label fields are translation keys. */
export type PasskeyDetailsView = {
  readonly credentialId: string;
  readonly relyingPartyName: PasskeyNameView;
  readonly userName: PasskeyNameView;
  readonly algorithmLabelKey: string;
  readonly publicKeyFingerprint: string;
  readonly signatureCount: number;
  readonly discoverableLabelKey: string;
  readonly backupStatusLabelKey: string;
};

/** A device row: its translation key and the `{device}` replacement value. */
export type SecretHistoryDeviceView = {
  readonly labelKey: string;
  readonly value: string;
};

export enum SecretOriginDeviceKind {
  /** Imported or carried-forward items have no creating device. */
  NotApplicable = "not-applicable",
  Recorded = "recorded",
}

export type SecretOriginDeviceView =
  | { readonly kind: SecretOriginDeviceKind.NotApplicable }
  | {
      readonly kind: SecretOriginDeviceKind.Recorded;
      readonly device: SecretHistoryDeviceView;
    };

export enum SecretRevisionKind {
  /** The first recorded version is current. */
  Original = "original",
  Revised = "revised",
}

export type SecretRevisionView =
  | { readonly kind: SecretRevisionKind.Original }
  | {
      readonly kind: SecretRevisionKind.Revised;
      readonly at: string;
      readonly device: SecretHistoryDeviceView;
    };

/** Event-log history of one item; label fields are translation keys. */
export type SecretHistoryView = {
  readonly originLabelKey: string;
  readonly originAt: string;
  readonly originDevice: SecretOriginDeviceView;
  readonly revision: SecretRevisionView;
};

export interface VaultStorageSynchronizationRequest {
  readonly manager: NookVaultManager;
  readonly connection: NookStorageConnection;
}

export function isoTimestamp(): string {
  return new Date().toISOString();
}

export class VaultManagerRuntime {
  async open(): Promise<Result<NookVaultManager, VaultEngineFailure>> {
    const manager = await new VaultManagerStartup(
      configured_vault_application(),
    ).open();
    if (manager.isOk()) {
      try {
        browserLogRuntime.initWasmLogging();
        this.drainStatusIntoLog(manager.value.status_receiver());
      } catch {
        manager.value.free();
        return err(VaultEngineFailure.ManagerCreation);
      }
    }
    return manager;
  }

  /** The detached receiver holds no manager borrow while waiting for statuses. */
  private drainStatusIntoLog(receiver: NookVaultStatusReceiver): void {
    const log = browserLogRuntime.createLogger("wasm");
    const receive = Effect.tryPromise(() => receiver.next_status_batch());
    const untilClosed: Effect.Repeat.Options<NookVaultStatusBatch> = {
      until: (batch) => batch.kind === "Closed",
    };
    Effect.runFork(
      receive.pipe(
        Effect.tap((batch) => {
          switch (batch.kind) {
            case "Closed":
              return Effect.void;
            case "Messages":
              return Effect.sync(() => batch.messages.forEach(log.debug));
          }
        }),
        Effect.repeat(untilClosed),
        Effect.catch((error) =>
          Effect.sync(() => {
            const category: Pick<NookFailure, "kind"> = {
              kind: OperationFailure.caught(error.cause).failure.kind,
            };
            const warning: SerializedLogContext = {
              message: "status channel failed",
              serializedContext: JSON.stringify(category),
            };
            log.warnWithContext(warning);
          }),
        ),
        Effect.ensuring(Effect.sync(() => receiver.free())),
        Effect.uninterruptible,
      ),
    );
  }
}

/** Narrow the generated wasm transport result at its API boundary. */
export class VaultStorageSynchronization {
  constructor(private readonly request: VaultStorageSynchronizationRequest) {}

  async run(): Promise<Result<NookVaultSyncResult, VaultStorageFailure>> {
    const { manager, connection } = this.request;
    try {
      return ok(await manager.sync_vault_from_storage(connection));
    } catch (failure) {
      return err(new NativeVaultStorageFailure(failure));
    }
  }
}

/** Build a validated YAML payload from a core-owned secret form variant. */
export function buildSecretYaml(fields: NookSecretFormFields): string {
  try {
    return build_secret_yaml(fields);
  } finally {
    fields.free();
  }
}
