import { Effect } from "effect";
import { err, ok, type Result } from "neverthrow";
import {
  passkey_failure_report,
  type DeviceMode,
  type NookVaultManager,
  type PasskeyFailureReport,
  type PasskeyFailureRequest,
} from "$app-wasm";
import { OperationFailure } from "$lib/runtime/storage-failure";

export interface DeviceProtectionSetup {
  readonly passkeyLabel: string;
  readonly deviceMode: DeviceMode;
}

export enum PasskeyDeviceProtectionSuccess {
  Configured = "configured",
  Unlocked = "unlocked",
  Recovered = "recovered",
}

export type PasskeyCeremonyDiagnostic = Pick<
  PasskeyFailureRequest,
  "action" | "failure"
>;

/** Rust selects the guidance. Only the action and typed cause enter diagnostics. */
export class PasskeyCeremonyFailure {
  readonly sourceType = "passkey";
  readonly translationKey: PasskeyFailureReport["messageKey"];
  readonly disposition: PasskeyFailureReport["disposition"];

  constructor(readonly diagnostic: PasskeyCeremonyDiagnostic) {
    const request: PasskeyFailureRequest = {
      ...diagnostic,
      hostname: location.hostname,
    };
    const report = passkey_failure_report(request);
    this.translationKey = report.messageKey;
    this.disposition = report.disposition;
  }
}

interface Ceremony {
  readonly action: PasskeyFailureRequest["action"];
  readonly execute: () => Promise<void>;
  readonly success: PasskeyDeviceProtectionSuccess;
}

interface CeremonyAttempt {
  readonly try: Ceremony["execute"];
  readonly catch: (cause: unknown) => PasskeyCeremonyFailure;
}

type CeremonyResult = Promise<
  Result<PasskeyDeviceProtectionSuccess, PasskeyCeremonyFailure>
>;

export class PasskeyDeviceProtection {
  constructor(private readonly manager: NookVaultManager) {}

  setup({ passkeyLabel, deviceMode }: DeviceProtectionSetup): CeremonyResult {
    const ceremony: Ceremony = {
      action: "create",
      execute: () =>
        this.manager.setup_device_protection_with_passkey_mode(
          location.hostname,
          "Nook",
          passkeyLabel,
          deviceMode,
        ),
      success: PasskeyDeviceProtectionSuccess.Configured,
    };
    return this.run(ceremony);
  }

  unlock(): CeremonyResult {
    const ceremony: Ceremony = {
      action: "unlock",
      execute: () =>
        this.manager.unlock_device_protection_with_passkey(location.hostname),
      success: PasskeyDeviceProtectionSuccess.Unlocked,
    };
    return this.run(ceremony);
  }

  /** An existing passkey protects an independent, browser-local device key. */
  protectInvited(): CeremonyResult {
    const ceremony: Ceremony = {
      action: "recover",
      execute: () =>
        this.manager.setup_invited_device_with_passkey(location.hostname),
      success: PasskeyDeviceProtectionSuccess.Configured,
    };
    return this.run(ceremony);
  }

  protectSeparate(): CeremonyResult {
    const ceremony: Ceremony = {
      action: "recover",
      execute: () =>
        this.manager.protect_separate_identity_with_passkey(location.hostname),
      success: PasskeyDeviceProtectionSuccess.Configured,
    };
    return this.run(ceremony);
  }

  recover(): CeremonyResult {
    const ceremony: Ceremony = {
      action: "recover",
      execute: () =>
        this.manager.recover_device_protection_with_passkey(location.hostname),
      success: PasskeyDeviceProtectionSuccess.Recovered,
    };
    return this.run(ceremony);
  }

  private async run({ action, execute, success }: Ceremony): CeremonyResult {
    const attempt: CeremonyAttempt = {
      try: execute,
      catch: (cause) => {
        const diagnostic: PasskeyCeremonyDiagnostic = {
          action,
          failure: OperationFailure.caught(cause).failure,
        };
        return new PasskeyCeremonyFailure(diagnostic);
      },
    };
    const result = await Effect.runPromise(
      Effect.result(Effect.tryPromise(attempt)),
    );
    switch (result._tag) {
      case "Failure":
        return err(result.failure);
      case "Success":
        return ok(success);
    }
  }
}
