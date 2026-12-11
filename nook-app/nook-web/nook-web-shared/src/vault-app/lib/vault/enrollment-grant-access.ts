import { err, ok, type Result } from "neverthrow";
import { verify_joiner_account, type GoogleDriveAccess } from "$app-wasm";
import { NativeVaultStorageFailure } from "$lib/runtime/storage-failure";
import {
  googleOAuthSession,
  GoogleOAuthPrompt,
  GoogleAccountIdentityKind,
  type GoogleOAuthTokens,
} from "$lib/auth/google/oauth";
import type { OAuthFailure } from "$lib/auth/oauth-failure";


type VerifyAccount = { readonly invited: string; readonly email: string };
type VerifyDrive = {
  readonly invited: string;
  readonly authorization: GoogleOAuthTokens;
};
type DriveGrantAuthorization = {
  readonly account: string;
  readonly onChecking: () => void;
};
type DriveGrantResult = Result<
  GoogleDriveAccess,
  NativeVaultStorageFailure | OAuthFailure
>;

export class EnrollmentGrantAccounts {
  static verify({
    invited,
    email,
  }: VerifyAccount): Result<string, NativeVaultStorageFailure> {
    try {
      verify_joiner_account(invited, email);
      return ok(email);
    } catch (cause) {
      return err(new NativeVaultStorageFailure(cause));
    }
  }

  /** Get the actual email for this exact token. A profile display name is not an identity. */
  static async drive({
    invited,
    authorization,
  }: VerifyDrive): Promise<DriveGrantResult> {
    const lookup: Parameters<
      typeof googleOAuthSession.fetchGoogleAccountEmail
    >[0] = { accessToken: authorization.accessToken, requireEmail: true };
    const current = await googleOAuthSession.fetchGoogleAccountEmail(lookup);
    if (current.isErr()) return err(current.error);
    const check: VerifyAccount = {
      invited,
      email:
        current.value.kind === GoogleAccountIdentityKind.Available
          ? current.value.label
          : "",
    };
    const verified = EnrollmentGrantAccounts.verify(check);
    if (verified.isErr()) return err(verified.error);
    const access: GoogleDriveAccess = {
      authorization,
      account: { state: "email", email: verified.value },
    };
    return ok(access);
  }

  /** The prepared GIS client opens its consent window within this click. */
  static async authorizeDrive({
    account,
    onChecking,
  }: DriveGrantAuthorization): Promise<DriveGrantResult> {
    const request: Parameters<
      typeof googleOAuthSession.requestGoogleDriveSharedAccess
    >[0] = {
      accountHint: account,
      prompt: GoogleOAuthPrompt.Consent,
    };
    const tokens =
      await googleOAuthSession.requestGoogleDriveSharedAccess(request);
    if (tokens.isErr()) return err(tokens.error);
    onChecking();
    const verification: VerifyDrive = {
      invited: account,
      authorization: tokens.value,
    };
    return EnrollmentGrantAccounts.drive(verification);
  }
}
