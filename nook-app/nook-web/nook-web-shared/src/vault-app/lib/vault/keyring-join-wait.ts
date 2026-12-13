import type {
  NookProviderSource,
  NookRemoteSource,
  ProviderDraft,
} from "$app-wasm";

/** One keyring this browser asks to join, on the provider that holds it. */
export type KeyringJoinIntent = {
  readonly source: NookProviderSource;
  /** A guided connection retained in memory during a deliberate new-key handoff. */
  readonly guidedDraft?: ProviderDraft;
  readonly keyringId: string;
  /** The keyring's listed name; a new local keyring for it takes it. */
  readonly label: string;
};

export enum KeyringJoinWaitKind {
  Idle = "idle",
  /** No key is unlocked here: the device protection gate runs first. */
  Device = "device",
  /** The key in use belongs to a keyring: a new local keyring's key
   * ceremony runs first. Rust has staged that keyring. */
  NewKey = "new-key",
}

/** What a join does once its fresh key exists. */
export enum KeyringJoinPurpose {
  /** Ask one of the keyring's devices to let this browser in. */
  Ask = "ask",
  /** Let this browser in with one of the keyring's recovery passphrases:
   * its words are typed next. */
  Recover = "recover",
}

/** A join that waits for the fresh, protected key it asks with. */
export type WaitingKeyringJoin =
  | {
      readonly kind: KeyringJoinWaitKind.Device;
      readonly join: KeyringJoinIntent;
      readonly purpose: KeyringJoinPurpose;
    }
  | {
      readonly kind: KeyringJoinWaitKind.NewKey;
      readonly join: KeyringJoinIntent;
      readonly purpose: KeyringJoinPurpose;
    };

export type KeyringJoinWait =
  { readonly kind: KeyringJoinWaitKind.Idle } | WaitingKeyringJoin;

export enum KeyringRecoveryKind {
  /** No keyring waits for its recovery words. */
  None = "none",
  /** This browser's fresh key exists: the words of one of the keyring's
   * recovery passphrases are typed next. */
  Words = "words",
}

/** The keyring a list of keyrings recovers with a passphrase, if any. */
export type KeyringRecovery =
  | { readonly kind: KeyringRecoveryKind.None }
  | {
      readonly kind: KeyringRecoveryKind.Words;
      readonly join: KeyringJoinIntent;
    };

export enum FirstRunJoinKind {
  /** Setup has not asked to join a keyring. */
  None = "none",
  /** Setup asked; a device of the keyring answers. */
  Asked = "asked",
  /** Setup joins with one of the keyring's recovery passphrases. */
  Recovering = "recovering",
}

/** The keyring first-run setup asked to join, or joins with a recovery
 * passphrase, if any. */
export type FirstRunJoin =
  | { readonly kind: FirstRunJoinKind.None }
  | {
      readonly kind: FirstRunJoinKind.Asked;
      readonly join: KeyringJoinIntent;
    }
  | {
      readonly kind: FirstRunJoinKind.Recovering;
      readonly join: KeyringJoinIntent;
    };

/** A guided cloud choice adopted by a fresh, unlocked device key. */
export enum GuidedKeyringJoinPhase {
  Request = "request",
  Sending = "sending",
  Waiting = "waiting",
  Words = "words",
  Admitted = "admitted",
  Saving = "saving",
  Denied = "denied",
}

export type GuidedKeyringJoin = {
  readonly join: KeyringJoinIntent;
  readonly source: NookRemoteSource;
  readonly draft: ProviderDraft;
  readonly epoch: number;
  readonly deviceId: string;
  readonly purpose: KeyringJoinPurpose;
  readonly phase: GuidedKeyringJoinPhase;
};
