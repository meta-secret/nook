import {
  KeyringKeyKind,
  VaultCountMessage,
  vault_count_message_key,
  type NookKeyringHealth,
} from "$app-wasm";
import { Fingerprint, KeyRound, TextCursorInput } from "@lucide/svelte";
import type { Component } from "svelte";
import type { VaultState } from "$lib/vault.svelte";
import type { CatalogTranslationRequest } from "$lib/vault/translation";
import { I18N_KEYS, type I18nKey } from "../../../../generated/i18n-keys";
import { KeyringCardStatus, type KeyringCardView } from "./keyring-card-model";

/** The icon a keyring's badge shows for the kind of key this browser holds. */
export const KEYRING_KEY_KIND_ICONS = {
  [KeyringKeyKind.Passkey]: Fingerprint,
  [KeyringKeyKind.DevicePassphrase]: TextCursorInput,
  [KeyringKeyKind.NotOnThisBrowser]: KeyRound,
} satisfies Record<KeyringKeyKind, Component>;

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
    [KeyringKeyKind.DevicePassphrase]:
      I18N_KEYS.DeviceProtectionDevicePassphraseTitle,
    [KeyringKeyKind.NotOnThisBrowser]: I18N_KEYS.WorkspaceKeyKindNone,
  } satisfies Record<KeyringKeyKind, I18nKey>;

  /** The heading of a keyring's sign-in keys in its overview details. */
  private static readonly keyHeadings = {
    [KeyringKeyKind.Passkey]: I18N_KEYS.IdentityOverviewKeysLink,
    [KeyringKeyKind.DevicePassphrase]:
      I18N_KEYS.DeviceProtectionDevicePassphraseTitle,
    [KeyringKeyKind.NotOnThisBrowser]: I18N_KEYS.WorkspaceSectionKeys,
  } satisfies Record<KeyringKeyKind, I18nKey>;

  constructor(private readonly vault: VaultState) {}

  status(status: KeyringCardStatus): string {
    return this.vault.t(KeyringCardLabels.statuses[status]);
  }

  keyHeading(kind: KeyringKeyKind): string {
    return this.vault.t(KeyringCardLabels.keyHeadings[kind]);
  }

  keyCount(count: number): string {
    const request: Parameters<VaultState["t"]>[0] = {
      key: vault_count_message_key(VaultCountMessage.KeyringKeys, count),
      replacements: { count: String(count) },
    };
    return this.vault.t(request);
  }

  keys(card: KeyringCardView): string {
    const summary: CatalogTranslationRequest = {
      key: I18N_KEYS.WorkspaceKeyKindSummary,
      replacements: {
        kind: this.vault.t(KeyringCardLabels.keyKinds[card.keyKind]),
        quantity: this.keyCount(card.keyCount),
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
