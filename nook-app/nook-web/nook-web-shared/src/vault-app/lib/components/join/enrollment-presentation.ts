import { err, ok, type Result } from "neverthrow";
import {
  decrypt_enrollment_payload,
  OnboardingType,
  peek_enrollment_issued_at,
  provider_draft_credential_readiness,
  type NookEnrollmentProvider,
  type ProviderKind,
  type StorageProvider,
} from "$app-wasm";
import { NativeVaultStorageFailure } from "$lib/runtime/storage-failure";

import {
  findSharedGrantProvider,
  SharedStorageTargetKind,
} from "$lib/vault/password-enrollment";

export type EnrollmentCloud = {
  readonly kind: ProviderKind;
  readonly access: "included" | "key" | "shared";
  readonly account?: string;
  readonly saved?: boolean;
};

type EnrollmentOpen = {
  readonly code: string;
  readonly password: string;
  readonly providers?: StorageProvider[];
};

/** Public handoff instructions derived from the envelope only after decryption. */
export class EnrollmentPresentation {
  static valid(code: string): boolean {
    try {
      peek_enrollment_issued_at(code);
      return true;
    } catch {
      return false;
    }
  }

  static open({
    code,
    password,
    providers: saved = [],
  }: EnrollmentOpen): Result<
    readonly EnrollmentCloud[],
    NativeVaultStorageFailure
  > {
    try {
      const payload = decrypt_enrollment_payload(code, password);
      try {
        const providers = payload.providers;
        try {
          return ok(
            providers.map((provider) =>
              EnrollmentPresentation.cloud(provider, saved),
            ),
          );
        } finally {
          for (const provider of providers) provider.free();
        }
      } finally {
        payload.free();
      }
    } catch (failure) {
      return err(new NativeVaultStorageFailure(failure));
    }
  }

  private static cloud(
    provider: NookEnrollmentProvider,
    saved: StorageProvider[],
  ): EnrollmentCloud {
    const kind = provider.type;
    if (provider.onboardingType === OnboardingType.SharedProviderGrant) {
      const account = provider.sharedJoinerIdentity;
      if (kind.type === "oauth-file") {
        const search: Parameters<typeof findSharedGrantProvider>[0] = {
          providers: saved,
          preset: kind.preset,
          target: {
            kind: SharedStorageTargetKind.Bound,
            storageTargetId: provider.sharedStorageTargetId,
          },
        };
        return {
          kind,
          access: "shared",
          account,
          saved: findSharedGrantProvider(search).kind === "existing",
        };
      }
      return { kind, access: "shared", account };
    }
    const credentials = provider_draft_credential_readiness(
      provider.provider_draft(),
    );
    return { kind, access: credentials.state === "ready" ? "included" : "key" };
  }
}
