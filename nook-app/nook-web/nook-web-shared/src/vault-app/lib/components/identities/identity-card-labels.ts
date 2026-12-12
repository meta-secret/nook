import { I18N_KEYS, type I18nKey } from "../../../../generated/i18n-keys";
import { IdentityCardStatus, IdentityKeyKind } from "./identity-card-model";

export const statusLabels = {
  [IdentityCardStatus.Locked]: I18N_KEYS.WorkspaceStatusLocked,
  [IdentityCardStatus.Unlocked]: I18N_KEYS.WorkspaceStatusUnlocked,
  [IdentityCardStatus.Inactive]: I18N_KEYS.WorkspaceStatusInactive,
  [IdentityCardStatus.Elsewhere]: I18N_KEYS.WorkspaceStatusElsewhere,
} satisfies Record<IdentityCardStatus, I18nKey>;

export const keyLabels = {
  [IdentityKeyKind.Passkey]: I18N_KEYS.WorkspaceKeyKindPasskey,
  [IdentityKeyKind.Pin]: I18N_KEYS.WorkspaceKeyKindPin,
  [IdentityKeyKind.Mixed]: I18N_KEYS.WorkspaceKeyKindMixed,
  [IdentityKeyKind.None]: I18N_KEYS.WorkspaceKeyKindNone,
} satisfies Record<IdentityKeyKind, I18nKey>;
