import type {
  FailureReport,
  NookStorageConnection,
  ProviderKind,
} from "$app-wasm";
import type { VaultStorageFailureKind } from "$lib/runtime/storage-failure";

type ProviderType = NookStorageConnection["mode"] | ProviderKind["type"];

interface ProviderFailureLogContextRequest {
  readonly provider_type: ProviderType;
  readonly failure_kind: VaultStorageFailureKind;
  readonly report: FailureReport;
}

/** Only the transport kind, storage action and Rust's redacted report cross
 * the logging boundary. Provider rows and connection arguments hold secrets. */
export class ProviderFailureLogContext {
  private constructor(
    private readonly request: ProviderFailureLogContextRequest,
  ) {}

  static from(
    request: ProviderFailureLogContextRequest,
  ): ProviderFailureLogContext {
    return new ProviderFailureLogContext(request);
  }

  serialize(): string {
    const { provider_type, failure_kind, report } = this.request;
    const context: Omit<ProviderFailureLogContextRequest, "report"> &
      FailureReport = { provider_type, failure_kind, ...report };
    return JSON.stringify(context);
  }
}
