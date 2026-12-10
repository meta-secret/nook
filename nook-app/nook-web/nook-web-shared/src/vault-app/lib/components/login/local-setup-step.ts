import {
  ExtensionSetupOfferKind,
  type ExtensionSetupOffer,
} from "$lib/app/extension-setup";

/** The sub-steps a fresh device walks through its local setup. */
export enum LocalSetupTrack {
  /** Protect this device, then choose storage. */
  Storage = "storage",
  /** Protect this device, offer the browser extension, then choose storage. */
  ExtensionStorage = "extension-storage",
  /** Protect this device, create its vault, then it is ready. */
  Vault = "vault",
}

/** The local setup step a screen shows once this device is protected. */
export enum LocalSetupStep {
  /** Offer the browser extension before storage is chosen. */
  Extension = "extension",
  /** Choose storage where this browser is not offered the extension. */
  Storage = "storage",
  /** Choose storage after the browser extension step. */
  StorageAfterExtension = "storage-after-extension",
  /** Create the first vault. */
  Vault = "vault",
  /** The vault is saved on this device. */
  Ready = "ready",
}

export type LocalSetupPosition = {
  readonly track: LocalSetupTrack;
  /** The step's 1-based place on its track; protection is step 1. */
  readonly current: 2 | 3;
};

export function localSetupPosition(step: LocalSetupStep): LocalSetupPosition {
  switch (step) {
    case LocalSetupStep.Extension:
      return { track: LocalSetupTrack.ExtensionStorage, current: 2 };
    case LocalSetupStep.StorageAfterExtension:
      return { track: LocalSetupTrack.ExtensionStorage, current: 3 };
    case LocalSetupStep.Storage:
      return { track: LocalSetupTrack.Storage, current: 2 };
    case LocalSetupStep.Vault:
      return { track: LocalSetupTrack.Vault, current: 2 };
    case LocalSetupStep.Ready:
      return { track: LocalSetupTrack.Vault, current: 3 };
  }
}

/** Storage is chosen right after protection unless this browser is offered
 * the extension first. */
export function storageTrackFor(offer: ExtensionSetupOffer): LocalSetupTrack {
  switch (offer.kind) {
    case ExtensionSetupOfferKind.Hidden:
      return LocalSetupTrack.Storage;
    case ExtensionSetupOfferKind.Visible:
      return LocalSetupTrack.ExtensionStorage;
  }
}
