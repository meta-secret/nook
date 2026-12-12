import {
  VaultCountMessage,
  vault_count_message_key,
  type NookIdentityHealth,
} from "$app-wasm";
import type { VaultState } from "$lib/vault.svelte";
import type { CatalogTranslationRequest } from "$lib/vault/translation";
import { I18N_KEYS, type I18nKey } from "../../../../generated/i18n-keys";
import {
  IdentityCardStatus,
  IdentityKeyKind,
  type IdentityCardView,
} from "./identity-card-model";

/** Shared wording for the card, its switcher and its protection checklist. */
export class IdentityCardLabels {
  private static readonly statuses = {
    [IdentityCardStatus.Locked]: I18N_KEYS.WorkspaceStatusLocked,
    [IdentityCardStatus.Unlocked]: I18N_KEYS.WorkspaceStatusUnlocked,
    [IdentityCardStatus.Inactive]: I18N_KEYS.WorkspaceStatusInactive,
    [IdentityCardStatus.Elsewhere]: I18N_KEYS.WorkspaceStatusElsewhere,
  } satisfies Record<IdentityCardStatus, I18nKey>;

  private static readonly keyKinds = {
    [IdentityKeyKind.Passkey]: I18N_KEYS.WorkspaceKeyKindPasskey,
    [IdentityKeyKind.Pin]: I18N_KEYS.WorkspaceKeyKindPin,
    [IdentityKeyKind.Mixed]: I18N_KEYS.WorkspaceKeyKindMixed,
    [IdentityKeyKind.None]: I18N_KEYS.WorkspaceKeyKindNone,
  } satisfies Record<IdentityKeyKind, I18nKey>;

  constructor(private readonly vault: VaultState) {}

  status(status: IdentityCardStatus): string {
    return this.vault.t(IdentityCardLabels.statuses[status]);
  }

  keys(card: IdentityCardView): string {
    const count: Parameters<VaultState["t"]>[0] = {
      key: vault_count_message_key(
        VaultCountMessage.KeyringKeys,
        card.keyCount,
      ),
      replacements: { count: String(card.keyCount) },
    };
    const summary: CatalogTranslationRequest = {
      key: I18N_KEYS.WorkspaceKeyKindSummary,
      replacements: {
        kind: this.vault.t(IdentityCardLabels.keyKinds[card.keyKind]),
        quantity: this.vault.t(count),
      },
    };
    return this.vault.t(summary);
  }

  progress(health: NookIdentityHealth): string {
    const { done, total } = health.progress;
    const progress: CatalogTranslationRequest = {
      key: I18N_KEYS.IdentityProtectionRowProgress,
      replacements: { done: String(done), total: String(total) },
    };
    return this.vault.t(progress);
  }
}
