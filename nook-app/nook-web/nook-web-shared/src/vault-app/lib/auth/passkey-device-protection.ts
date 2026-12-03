import { err, ok, type Result } from "neverthrow";
import { I18N_KEYS } from "../../../generated/i18n-keys";
import { DeviceMode, type NookVaultManager } from "$app-wasm";

const PASSKEY_PRF_UNAVAILABLE = "PASSKEY_PRF_UNAVAILABLE";
const PASSKEY_UNAVAILABLE = "PASSKEY_UNAVAILABLE";
const PASSKEY_CEREMONY_BLOCKED = "PASSKEY_CEREMONY_BLOCKED";
const PASSKEY_CEREMONY_NOT_ALLOWED = "PASSKEY_CEREMONY_NOT_ALLOWED";

const SAFE_PASSKEY_ERROR_NAMES = new Set([
  "NotAllowedError",
  "NotSupportedError",
  "SecurityError",
  "InvalidStateError",
  "AbortError",
  "NetworkError",
  "UnknownError",
]);

export enum PasskeyCeremonyOutcome {
  PasskeyUnavailable = "passkey_unavailable",
  PrfUnavailable = "passkey_prf_unavailable",
  CeremonyNotAllowed = "passkey_ceremony_not_allowed",
  CeremonyBlocked = "passkey_ceremony_blocked",
  CeremonyFailed = "passkey_ceremony_failed",
}

export function isPasskeyUnavailableError(error: unknown): boolean {
  return error instanceof Error && error.message.includes(PASSKEY_UNAVAILABLE);
}

export function isPasskeyPrfUnavailableError(error: unknown): boolean {
  return (
    error instanceof Error && error.message.includes(PASSKEY_PRF_UNAVAILABLE)
  );
}

export function isPasskeyCeremonyNotAllowedError(error: unknown): boolean {
  return (
    error instanceof Error &&
    error.message.includes(PASSKEY_CEREMONY_NOT_ALLOWED)
  );
}

export function passkeyCeremonyOutcome(error: unknown): PasskeyCeremonyOutcome {
  if (isPasskeyUnavailableError(error)) {
    return PasskeyCeremonyOutcome.PasskeyUnavailable;
  }
  if (isPasskeyPrfUnavailableError(error)) {
    return PasskeyCeremonyOutcome.PrfUnavailable;
  }
  if (isPasskeyCeremonyNotAllowedError(error)) {
    return PasskeyCeremonyOutcome.CeremonyNotAllowed;
  }
  if (error instanceof Error && error.message === PASSKEY_CEREMONY_BLOCKED) {
    return PasskeyCeremonyOutcome.CeremonyBlocked;
  }
  return PasskeyCeremonyOutcome.CeremonyFailed;
}

/** Sanitized fields safe to persist for diagnostic log correlation. */
export function sanitizedPasskeyCeremonyData(error: unknown): {
  outcome: PasskeyCeremonyOutcome;
  errorName?: string;
} {
  const outcome = passkeyCeremonyOutcome(error);
  const errorName = sanitizedPasskeyErrorName(error);
  return errorName.kind === SanitizedPasskeyErrorNameKind.Safe
    ? { outcome, errorName: errorName.name }
    : { outcome };
}

enum SanitizedPasskeyErrorNameKind {
  Omitted = "omitted",
  Safe = "safe",
}

type SanitizedPasskeyErrorName =
  | { kind: SanitizedPasskeyErrorNameKind.Omitted }
  | { kind: SanitizedPasskeyErrorNameKind.Safe; name: string };

export type DeviceProtectionSetup = {
  readonly manager: NookVaultManager;
  readonly passkeyLabel: string;
  readonly deviceMode: DeviceMode;
};

function sanitizedPasskeyErrorName(error: unknown): SanitizedPasskeyErrorName {
  if (!(error instanceof Error)) {
    return { kind: SanitizedPasskeyErrorNameKind.Omitted };
  }
  if (SAFE_PASSKEY_ERROR_NAMES.has(error.name)) {
    return { kind: SanitizedPasskeyErrorNameKind.Safe, name: error.name };
  }

  const fromMessage = error.message.match(
    /\b(NotAllowedError|NotSupportedError|SecurityError|InvalidStateError|AbortError|NetworkError|UnknownError)\b/,
  );
  const name = fromMessage?.[1];
  return name
    ? { kind: SanitizedPasskeyErrorNameKind.Safe, name }
    : { kind: SanitizedPasskeyErrorNameKind.Omitted };
}

export enum PasskeyCeremonyAction {
  Create = "create",
  Recover = "recover",
  Unlock = "unlock",
}

export enum PasskeyFallback {
  Unchanged = "unchanged",
  OfferPin = "offer-pin",
}

export enum PasskeyDeviceProtectionSuccess {
  Configured = "configured",
  Unlocked = "unlocked",
  Recovered = "recovered",
}

export type PasskeyCeremonyFailureInput = {
  readonly action: PasskeyCeremonyAction;
  readonly diagnostic: ReturnType<typeof sanitizedPasskeyCeremonyData>;
};

const PASSKEY_FAILURE_MESSAGES = {
  [PasskeyCeremonyAction.Create]: {
    [PasskeyCeremonyOutcome.CeremonyFailed]:
      I18N_KEYS.DeviceProtectionPasskeyCreateFailed,
    [PasskeyCeremonyOutcome.CeremonyNotAllowed]:
      I18N_KEYS.DeviceProtectionPasskeyCreateNotAllowed,
    [PasskeyCeremonyOutcome.PasskeyUnavailable]:
      I18N_KEYS.DeviceProtectionPasskeyUnavailablePinFallbackReady,
    [PasskeyCeremonyOutcome.PrfUnavailable]:
      I18N_KEYS.DeviceProtectionPinFallbackReady,
  },
  [PasskeyCeremonyAction.Recover]: {
    [PasskeyCeremonyOutcome.CeremonyFailed]:
      I18N_KEYS.DeviceProtectionPasskeyUseFailed,
    [PasskeyCeremonyOutcome.CeremonyNotAllowed]:
      I18N_KEYS.DeviceProtectionPasskeyRecoveryNotAllowed,
    [PasskeyCeremonyOutcome.PasskeyUnavailable]:
      I18N_KEYS.DeviceProtectionRecoveryPasskeyUnavailablePinFallbackReady,
    [PasskeyCeremonyOutcome.PrfUnavailable]:
      I18N_KEYS.DeviceProtectionRecoveryPinFallbackReady,
  },
  [PasskeyCeremonyAction.Unlock]: {
    [PasskeyCeremonyOutcome.CeremonyFailed]:
      I18N_KEYS.DeviceProtectionPasskeyUnlockFailed,
    [PasskeyCeremonyOutcome.CeremonyNotAllowed]:
      I18N_KEYS.DeviceProtectionPasskeyUnlockNotAllowed,
    [PasskeyCeremonyOutcome.PasskeyUnavailable]:
      I18N_KEYS.DeviceProtectionPasskeyUnlockUnavailable,
    [PasskeyCeremonyOutcome.PrfUnavailable]:
      I18N_KEYS.DeviceProtectionPasskeyUnlockUnavailable,
  },
} as const;

/** Admits a foreign ceremony failure without retaining its error or credential data. */
export class PasskeyCeremonyFailure {
  readonly diagnostic: ReturnType<typeof sanitizedPasskeyCeremonyData>;
  private readonly action: PasskeyCeremonyAction;

  constructor(input: PasskeyCeremonyFailureInput) {
    this.action = input.action;
    this.diagnostic = input.diagnostic;
  }
  get fallback(): PasskeyFallback {
    if (this.action === PasskeyCeremonyAction.Unlock)
      return PasskeyFallback.Unchanged;
    switch (this.diagnostic.outcome) {
      case PasskeyCeremonyOutcome.PasskeyUnavailable:
      case PasskeyCeremonyOutcome.PrfUnavailable:
        return PasskeyFallback.OfferPin;
      case PasskeyCeremonyOutcome.CeremonyNotAllowed:
      case PasskeyCeremonyOutcome.CeremonyBlocked:
      case PasskeyCeremonyOutcome.CeremonyFailed:
        return PasskeyFallback.Unchanged;
    }
  }
  get translationKey() {
    const outcome = this.diagnostic.outcome;
    if (outcome === PasskeyCeremonyOutcome.CeremonyBlocked) {
      // The address only selects guidance. The ceremony still uses the exact RP ID.
      return location.hostname === "[::1]" ||
        /^127(?:\.\d{1,3}){3}$/.test(location.hostname)
        ? I18N_KEYS.DeviceProtectionPasskeyBlockedLoopback
        : I18N_KEYS.DeviceProtectionPasskeyBlocked;
    }
    return PASSKEY_FAILURE_MESSAGES[this.action][outcome];
  }
}

export async function setupDeviceProtection({
  manager,
  passkeyLabel,
  deviceMode,
}: DeviceProtectionSetup): Promise<
  Result<PasskeyDeviceProtectionSuccess, PasskeyCeremonyFailure>
> {
  try {
    await manager.setup_device_protection_with_passkey_mode(
      location.hostname,
      "Nook",
      passkeyLabel,
      deviceMode,
    );
    return ok(PasskeyDeviceProtectionSuccess.Configured);
  } catch (failure) {
    const input: PasskeyCeremonyFailureInput = {
      action: PasskeyCeremonyAction.Create,
      diagnostic: sanitizedPasskeyCeremonyData(failure),
    };
    return err(new PasskeyCeremonyFailure(input));
  }
}

export async function unlockDeviceProtection(
  manager: NookVaultManager,
): Promise<Result<PasskeyDeviceProtectionSuccess, PasskeyCeremonyFailure>> {
  try {
    await manager.unlock_device_protection_with_passkey(location.hostname);
    return ok(PasskeyDeviceProtectionSuccess.Unlocked);
  } catch (failure) {
    const input: PasskeyCeremonyFailureInput = {
      action: PasskeyCeremonyAction.Unlock,
      diagnostic: sanitizedPasskeyCeremonyData(failure),
    };
    return err(new PasskeyCeremonyFailure(input));
  }
}

/** An existing passkey protects an independent, browser-local device key. */
export async function setupInvitedDeviceWithPasskey(
  manager: NookVaultManager,
): Promise<Result<PasskeyDeviceProtectionSuccess, PasskeyCeremonyFailure>> {
  try {
    await manager.setup_invited_device_with_passkey(location.hostname);
    return ok(PasskeyDeviceProtectionSuccess.Configured);
  } catch (failure) {
    const input: PasskeyCeremonyFailureInput = {
      action: PasskeyCeremonyAction.Recover,
      diagnostic: sanitizedPasskeyCeremonyData(failure),
    };
    return err(new PasskeyCeremonyFailure(input));
  }
}

export async function recoverDeviceProtectionWithPasskey(
  manager: NookVaultManager,
): Promise<Result<PasskeyDeviceProtectionSuccess, PasskeyCeremonyFailure>> {
  try {
    await manager.recover_device_protection_with_passkey(location.hostname);
    return ok(PasskeyDeviceProtectionSuccess.Recovered);
  } catch (failure) {
    const input: PasskeyCeremonyFailureInput = {
      action: PasskeyCeremonyAction.Recover,
      diagnostic: sanitizedPasskeyCeremonyData(failure),
    };
    return err(new PasskeyCeremonyFailure(input));
  }
}
