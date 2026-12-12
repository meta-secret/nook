import type {
  FailureReport,
  NookStorageConnection,
  ProviderKind,
} from "$app-wasm";
import type { VaultStorageFailureKind } from "$lib/runtime/storage-failure";

interface ProviderFailureLogContextRequest {
  readonly provider_type: NookStorageConnection["mode"] | ProviderKind["type"];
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
      FailureReport = {
      provider_type,
      failure_kind,
      operation: report.operation,
      messageKey: report.messageKey,
      failure: report.failure,
    };
    return JSON.stringify(context);
  }
}
