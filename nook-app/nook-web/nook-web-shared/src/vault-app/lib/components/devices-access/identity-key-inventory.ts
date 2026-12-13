import {
  device_access_credential_kind,
  DeviceAccessCredentialKind,
} from "$app-wasm";
import {
  DeviceAccessProtectionKind,
  NookIdentityLocalAccessKind,
} from "$app-wasm";
import { I18N_KEYS } from "../../../../generated/i18n-keys";
import type { VaultState } from "$lib/vault.svelte";
import { CurrentDeviceName } from "../settings/current-device-name";
import { type DashboardView } from "../devices-access-dashboard-state";
import type { IdentityDirectoryEntry } from "./identity-directory-view";
import { IdentityAccessPresentation } from "./identity-access-list";
import { AccessChainPresentation } from "./access-chain";
import {
  PASSKEY_CARD_SUMMARY_ABSENT,
  type PasskeyCardSummaryState,
} from "./passkey-card";

export enum IdentityKeyInventoryRowKind {
  Protector = "protector",
  Apps = "apps",
}

export type IdentityAppInventoryItem = {
  readonly key: string;
  readonly title: string;
  readonly relationship: string;
  readonly appId: string;
};

export type IdentityKeyInventoryRow = {
  readonly key: string;
  readonly kind: IdentityKeyInventoryRowKind;
  readonly title: string;
  readonly typeLabel: string;
  readonly lastUsed: string;
  readonly renamable: boolean;
  readonly passkeySummary: PasskeyCardSummaryState;
  readonly apps: readonly IdentityAppInventoryItem[];
};

type IdentityKeyInventoryRequest = {
  readonly vault: VaultState;
  readonly identity: IdentityDirectoryEntry;
  readonly view: DashboardView;
};

export class IdentityKeyInventory {
  constructor(private readonly request: IdentityKeyInventoryRequest) {}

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
      case DeviceAccessProtectionKind.CompanionSession:
        return vault.t(I18N_KEYS.DevicesAccessKeyTypeCompanion);
    }
  }

  get rows(): readonly IdentityKeyInventoryRow[] {
    const { vault, identity, view } = this.request;
    const rows: IdentityKeyInventoryRow[] = [];
    const linkedApps: IdentityAppInventoryItem[] = [];
    const currentIdentity =
      identity.localAccess === NookIdentityLocalAccessKind.CurrentBrowser;
    for (const [index, member] of identity.members.entries()) {
      const isCurrent = member.currentBrowser;
      const localProtection =
        currentIdentity && isCurrent ? view.protection : member.localProtection;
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
            : currentIdentity && isCurrent && identity.vaults.length > 0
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
          replacements: { identity: identity.label },
        };
        const linkedApp: IdentityAppInventoryItem = {
          ...appBase,
          relationship: vault.t(linkedRelationshipArgs),
        };
        linkedApps.push(linkedApp);
        continue;
      }

      const cardArgs: ConstructorParameters<
        typeof IdentityAccessPresentation
      >[0] = {
        vault,
        view,
      };
      const currentProtectorCards =
        currentIdentity && isCurrent
          ? new IdentityAccessPresentation(cardArgs).cards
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
      const protectorRow: IdentityKeyInventoryRow = {
        key: `protector:${member.appId}`,
        kind: IdentityKeyInventoryRowKind.Protector,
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
        replacements: { identity: identity.label },
      };
      const appsRow: IdentityKeyInventoryRow = {
        key: `apps:${identity.identityId}`,
        kind: IdentityKeyInventoryRowKind.Apps,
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
