import { googleOAuthSession } from "$lib/auth/google/oauth";
import { OAuthFailureKind, type OAuthFailure } from "$lib/auth/oauth-failure";
import {
  BrowserOAuthProvider,
  resolveCurrentOAuthOriginSupport,
} from "$lib/auth/oauth-origin";
import type { VaultState } from "$lib/vault.svelte";
import { type GoogleSignInOptions, VaultOAuthActions } from "$lib/vault/oauth";
import { I18N_KEYS, type I18nKey } from "../../../../generated/i18n-keys";

export function driveSignInError(failure: OAuthFailure): I18nKey {
  if (failure.kind === OAuthFailureKind.GooglePopupBlocked)
    return I18N_KEYS.JoinGooglePopupBlocked;
  if (failure.kind === OAuthFailureKind.GoogleCancelled)
    return I18N_KEYS.JoinGoogleCancelled;
  return I18N_KEYS.ProviderSetupGoogleSignInRetry;
}

/** Shared only by this sender's picker and its Drive dock. Preparing GIS
 * registers the narrow client; requesting a token remains a click action. */
export class GuidedDriveConsent {
  error = $state<I18nKey | false>(false);
  preparing = $state(false);
  private ready = false;
  private current: () => boolean = () => false;
  private resume: () => boolean = () => false;

  constructor(private readonly vault: VaultState) {}

  private get available(): boolean {
    return (
      googleOAuthSession.isGoogleOAuthConfigured() &&
      resolveCurrentOAuthOriginSupport(BrowserOAuthProvider.GoogleDrive)
        .supported
    );
  }

  async prepare(): Promise<void> {
    if (!this.available || this.preparing || this.ready) return;
    this.preparing = true;
    try {
      const result = await googleOAuthSession.prepareGoogleVaultFolderAuth();
      this.ready = result.isOk();
      this.error = result.isErr() ? driveSignInError(result.error) : false;
    } finally {
      this.preparing = false;
    }
  }

  /** Local creation establishes a new session without another consent prompt. */
  updateScope(current: () => boolean): void {
    this.current = current;
  }

  enter(current: () => boolean): void {
    this.current = current;
    if (!this.available) return;
    if (this.resume()) {
      this.error = false;
      return;
    }
    this.resume = () => false;
    if (this.ready) void this.signIn();
    else void this.prepare();
  }

  leave(): void {
    if (this.current())
      this.resume = new VaultOAuthActions(this.vault).rememberDriveSignIn();
    this.current = () => false;
    this.error = false;
  }

  async signIn(): Promise<void> {
    if (
      !this.current() ||
      !this.available ||
      this.preparing ||
      this.vault.googleOAuthBusy
    )
      return;
    if (!this.ready) {
      await this.prepare();
      return;
    }
    this.error = false;
    const active = this.current;
    const draft = this.vault.providerDraft;
    const current = () => active() && this.vault.providerDraft === draft;
    const options: GoogleSignInOptions = {
      reportFailure: (failure) => {
        if (current()) this.error = driveSignInError(failure);
      },
      current,
    };
    await new VaultOAuthActions(this.vault).signInWithGoogle(options);
  }
}
