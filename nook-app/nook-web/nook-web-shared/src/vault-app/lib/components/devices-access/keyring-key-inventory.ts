import {
  device_access_credential_kind,
  DeviceAccessCredentialKind,
} from "$app-wasm";
import {
  DeviceAccessProtectionKind,
  NookKeyringLocalAccessKind,
} from "$app-wasm";
import { I18N_KEYS } from "../../../../generated/i18n-keys";
import type { VaultState } from "$lib/vault.svelte";
import { CurrentDeviceName } from "../settings/current-device-name";
import { type DashboardView } from "../devices-access-dashboard-state";
import type { KeyringDirectoryEntry } from "./keyring-directory-view";
import { KeyringAccessPresentation } from "./keyring-access-list";
import { AccessChainPresentation } from "./access-chain";
import {
  PASSKEY_CARD_SUMMARY_ABSENT,
  type PasskeyCardSummaryState,
} from "./passkey-card";

export enum KeyringKeyInventoryRowKind {
  Protector = "protector",
  Apps = "apps",
}

export type KeyringAppInventoryItem = {
  readonly key: string;
  readonly title: string;
  readonly relationship: string;
  readonly appId: string;
};

export type KeyringKeyInventoryRow = {
  readonly key: string;
  readonly kind: KeyringKeyInventoryRowKind;
  readonly title: string;
  readonly typeLabel: string;
  readonly lastUsed: string;
  readonly renamable: boolean;
  readonly passkeySummary: PasskeyCardSummaryState;
  readonly apps: readonly KeyringAppInventoryItem[];
};

type KeyringKeyInventoryRequest = {
  readonly vault: VaultState;
  readonly keyring: KeyringDirectoryEntry;
  readonly view: DashboardView;
};

export class KeyringKeyInventory {
  constructor(private readonly request: KeyringKeyInventoryRequest) {}

  private protectorType(
    protection: Exclude<
      DeviceAccessProtectionKind,
      DeviceAccessProtectionKind.Missing
    >,
  ): string {
    const { vault } = this.request;
    switch (protection) {
      case DeviceAccessProtectionKind.PasskeyStandard:
      case DeviceAccessProtectionKind.PasskeyAntiHacker:
        return vault.t(I18N_KEYS.DevicesAccessKeyTypePasskey);
      case DeviceAccessProtectionKind.DevicePassphrase:
        return vault.t(I18N_KEYS.DeviceProtectionDevicePassphraseTitle);
      case DeviceAccessProtectionKind.CompanionSession:
        return vault.t(I18N_KEYS.DevicesAccessKeyTypeCompanion);
    }
  }

  get rows(): readonly KeyringKeyInventoryRow[] {
    const { vault, keyring, view } = this.request;
    const rows: KeyringKeyInventoryRow[] = [];
    const linkedApps: KeyringAppInventoryItem[] = [];
    const currentKeyring =
      keyring.localAccess === NookKeyringLocalAccessKind.CurrentBrowser;
    for (const [index, member] of keyring.members.entries()) {
      const isCurrent = member.currentBrowser;
      const localProtection =
        currentKeyring && isCurrent ? view.protection : member.localProtection;
      const isLocal = localProtection !== DeviceAccessProtectionKind.Missing;
      const isCompanion =
        isCurrent &&
        view.protection === DeviceAccessProtectionKind.CompanionSession;
      const fallbackTitleArgs: Parameters<typeof vault.t>[0] = {
        key: I18N_KEYS.DevicesAccessOtherAppKey,
        replacements: { count: String(index + 1) },
      };
      // An unnamed installation can describe this browser locally. Never
      // write that description into the shared member label.
      const nameRequest: ConstructorParameters<typeof CurrentDeviceName>[0] = {
        t: vault.t,
      };
      const appBase = {
        key: `app:${member.appId}`,
        title: member.label.displayText(() =>
          isCompanion
            ? vault.t(I18N_KEYS.DevicesAccessCompanionSession)
            : currentKeyring && isCurrent && keyring.vaults.length > 0
              ? new CurrentDeviceName(nameRequest).text
              : isCurrent || isLocal
                ? vault.t(I18N_KEYS.DevicesAccessThisBrowserAppKey)
                : vault.t(fallbackTitleArgs),
        ),
        appId: member.appId,
      };
      if (!isLocal) {
        const linkedRelationshipArgs: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.DevicesAccessAppLinkedToIdentity,
          replacements: { identity: keyring.label },
        };
        const linkedApp: KeyringAppInventoryItem = {
          ...appBase,
          relationship: vault.t(linkedRelationshipArgs),
        };
        linkedApps.push(linkedApp);
        continue;
      }

      const cardArgs: ConstructorParameters<
        typeof KeyringAccessPresentation
      >[0] = {
        vault,
        view,
      };
      const currentProtectorCards =
        currentKeyring && isCurrent
          ? new KeyringAccessPresentation(cardArgs).cards
          : [];
      const currentProtector = currentProtectorCards[0];
      const protectionLabelArgs: Parameters<
        AccessChainPresentation["protectionLabel"]
      >[0] = {
        protection: localProtection,
      };
      const [
        protectorTitle = new AccessChainPresentation(vault).protectionLabel(
          protectionLabelArgs,
        ),
      ] = [currentProtector?.title];
      const [protectorType = this.protectorType(localProtection)] = [
        currentProtector?.typeLabel,
      ];
      const protectedRelationshipArgs: Parameters<typeof vault.t>[0] = {
        key: I18N_KEYS.DevicesAccessAppProtectedBy,
        replacements: { protection: protectorTitle },
      };
      const protectorRow: KeyringKeyInventoryRow = {
        key: `protector:${member.appId}`,
        kind: KeyringKeyInventoryRowKind.Protector,
        title: protectorTitle,
        typeLabel: protectorType,
        lastUsed: ((...[v = vault.t(I18N_KEYS.DevicesAccessUnknown)]) => v)(
          currentProtector?.lastUsedLabel,
        ),
        renamable:
          Boolean(currentProtector) &&
          device_access_credential_kind(localProtection) ===
            DeviceAccessCredentialKind.Passkey,
        passkeySummary: ((...[v = PASSKEY_CARD_SUMMARY_ABSENT]) => v)(
          currentProtector?.passkeySummary,
        ),
        apps: [
          {
            ...appBase,
            relationship: vault.t(protectedRelationshipArgs),
          },
        ],
      };
      rows.push(protectorRow);
    }

    if (linkedApps.length > 0 || rows.length === 0) {
      const appsTitleArgs: Parameters<typeof vault.t>[0] = {
        key: I18N_KEYS.DevicesAccessAppsForIdentity,
        replacements: { identity: keyring.label },
      };
      const appsRow: KeyringKeyInventoryRow = {
        key: `apps:${keyring.keyringId}`,
        kind: KeyringKeyInventoryRowKind.Apps,
        title: vault.t(appsTitleArgs),
        typeLabel: vault.t(I18N_KEYS.DevicesAccessAppsHeading),
        lastUsed: vault.t(I18N_KEYS.DevicesAccessUnknown),
        renamable: false,
        passkeySummary: PASSKEY_CARD_SUMMARY_ABSENT,
        apps: linkedApps,
      };
      rows.push(appsRow);
    }
    return rows;
  }
}
