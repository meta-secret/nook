import { Cloud, Laptop, MonitorSmartphone } from "@lucide/svelte";
import { NookKeyringHealthStage } from "$app-wasm";
import { I18N_KEYS, type I18nKey } from "../../../../generated/i18n-keys";
import {
  FirstRunDiagramArrowKind,
  type FirstRunDiagramView,
} from "$lib/components/login/first-run-diagram";
import type { VaultState } from "$lib/vault.svelte";

/** Named values required by `mobileSyncJourney`. */
export type MobileSyncJourneyRequest = {
  readonly vault: VaultState;
  /** How far the keyring is kept, from nook-core's health. */
  readonly stage: NookKeyringHealthStage;
  readonly keyringName: string;
};

/** The Sync tab's journey: this browser → your cloud → other devices, the
 * place the keyring has reached filled in. */
export function mobileSyncJourney({
  vault,
  stage,
  keyringName,
}: MobileSyncJourneyRequest): FirstRunDiagramView {
  // The path shows possible destinations, not a live sync status.
  const label: Parameters<typeof vault.t>[0] = {
    key: I18N_KEYS.WorkspaceMobileSyncJourney,
    replacements: { name: keyringName },
  };
  return {
    label: vault.t(label),
    testId: "mobile-sync-journey",
    nodes: [
      {
        icons: [MonitorSmartphone],
        label: vault.t(I18N_KEYS.IdentityMenuBrowser),
        testId: "mobile-sync-journey-here",
        current: stage === NookKeyringHealthStage.LocalOnly,
        arrow: { kind: FirstRunDiagramArrowKind.Start },
      },
      {
        icons: [Cloud],
        label: vault.t(I18N_KEYS.JoinNodeProvider),
        testId: "mobile-sync-journey-cloud",
        current: stage === NookKeyringHealthStage.CopyKept,
        arrow: { kind: FirstRunDiagramArrowKind.Forward, label: "" },
      },
      {
        icons: [Laptop],
        label: vault.t(I18N_KEYS.FirstRunSyncDiagramDevices),
        testId: "mobile-sync-journey-devices",
        current: stage === NookKeyringHealthStage.MultiDevice,
        arrow: { kind: FirstRunDiagramArrowKind.Forward, label: "" },
      },
    ],
  };
}

/** What the Sync tab says above its journey. */
export type MobileSyncCopy = {
  readonly title: I18nKey;
  readonly body: I18nKey;
};

export function mobileSyncCopy(stage: NookKeyringHealthStage): MobileSyncCopy {
  switch (stage) {
    case NookKeyringHealthStage.LocalOnly:
      return {
        title: I18N_KEYS.WorkspaceMobileSyncLocalTitle,
        body: I18N_KEYS.WorkspaceMobileSyncLocalBody,
      };
    case NookKeyringHealthStage.CopyKept:
      return {
        title: I18N_KEYS.WorkspaceMobileSyncKeptTitle,
        body: I18N_KEYS.WorkspaceMobileSyncKeptBody,
      };
    case NookKeyringHealthStage.MultiDevice:
      return {
        title: I18N_KEYS.WorkspaceMobileSyncSharedTitle,
        body: I18N_KEYS.WorkspaceMobileSyncSharedBody,
      };
  }
}
