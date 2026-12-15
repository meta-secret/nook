import {
  VaultCountMessage,
  vault_count_message_key,
  type NookKeyringHealth,
} from "$app-wasm";
import type { VaultState } from "$lib/vault.svelte";
import type { CatalogTranslationRequest } from "$lib/vault/translation";
import { I18N_KEYS, type I18nKey } from "../../../../generated/i18n-keys";
import {
  KeyringCardStatus,
  KeyringKeyKind,
  type KeyringCardView,
} from "./keyring-card-model";

/** Shared wording for the card, its switcher and its protection checklist. */
export class KeyringCardLabels {
  private static readonly statuses = {
    [KeyringCardStatus.Locked]: I18N_KEYS.WorkspaceStatusLocked,
    [KeyringCardStatus.Unlocked]: I18N_KEYS.WorkspaceStatusUnlocked,
    [KeyringCardStatus.Inactive]: I18N_KEYS.WorkspaceStatusInactive,
    [KeyringCardStatus.Elsewhere]: I18N_KEYS.WorkspaceStatusElsewhere,
  } satisfies Record<KeyringCardStatus, I18nKey>;

  private static readonly keyKinds = {
    [KeyringKeyKind.Passkey]: I18N_KEYS.WorkspaceKeyKindPasskey,
    [KeyringKeyKind.WordPin]: I18N_KEYS.DeviceProtectionWordPinTitle,
    [KeyringKeyKind.None]: I18N_KEYS.WorkspaceKeyKindNone,
  } satisfies Record<KeyringKeyKind, I18nKey>;

  constructor(private readonly vault: VaultState) {}

  status(status: KeyringCardStatus): string {
    return this.vault.t(KeyringCardLabels.statuses[status]);
  }

  keys(card: KeyringCardView): string {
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
        kind: this.vault.t(KeyringCardLabels.keyKinds[card.keyKind]),
        quantity: this.vault.t(count),
      },
    };
    return this.vault.t(summary);
  }

  progress(health: NookKeyringHealth): string {
    const { done, total } = health.progress;
    const progress: CatalogTranslationRequest = {
      key: I18N_KEYS.IdentityProtectionRowProgress,
      replacements: { done: String(done), total: String(total) },
    };
    return this.vault.t(progress);
  }
}
