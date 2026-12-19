import { err, ok, type Result } from "neverthrow";
import {
  NativeVaultStorageFailure,
  type VaultStorageFailure,
} from "$lib/runtime/storage-failure";
import {
  DeviceAccessProtectionKind,
  type NookDeviceAccessSnapshot,
  type KeyringKeyKind,
  type NookDeviceAccessText,
  type NookDeviceVaultAccess,
  NookKeyringDirectorySelectionKind,
  type NookKeyringLocalAccessKind,
  NookKeyringMemberLabelKind,
  type NookKeyringMemberSnapshot,
  type NookKeyringSnapshot,
  type NookKeyringSetupState,
  type NookPasskeyTimestampEvidence,
  NookPasskeyTimestampEvidenceKind,
  type NookVaultManager,
  NookDeviceAccessTextKind,
  NookDeviceVaultAccessState,
} from "$app-wasm";
import {
  type DashboardTimestamp,
  DashboardTimestampKind,
  type DashboardText,
  KnownDashboardText,
  UnknownDashboardText,
  type DashboardView,
} from "../devices-access-dashboard-state";
import type { VaultAccessView } from "./access-chain";

export enum KeyringDirectoryLoadKind {
  Loading = "loading",
  Failed = "failed",
  Ready = "ready",
}

export enum KeyringDirectorySelectionKind {
  Empty = "empty",
  Selected = "selected",
}

export type KeyringMemberView = {
  readonly appId: string;
  readonly label: DashboardText;
  readonly currentBrowser: boolean;
  readonly localProtection: DeviceAccessProtectionKind;
};

export type KeyringDirectoryEntry = {
  readonly keyringId: string;
  /** Three words derived from the keyring id, for recognition. */
  readonly words: readonly string[];
  readonly label: string;
  readonly localAccess: NookKeyringLocalAccessKind;
  readonly setupState: NookKeyringSetupState;
  readonly pendingJoin: boolean;
  /** The kind of key this browser stores for the keyring. */
  readonly keyKind: KeyringKeyKind;
  readonly members: readonly KeyringMemberView[];
  readonly vaults: readonly VaultAccessView[];
};

export type KeyringDirectorySelection =
  | { readonly kind: KeyringDirectorySelectionKind.Empty }
  | {
      readonly kind: KeyringDirectorySelectionKind.Selected;
      readonly keyringId: string;
    };
export type KeyringDirectoryView = {
  readonly keyrings: readonly KeyringDirectoryEntry[];
  readonly selection: KeyringDirectorySelection;
};

export type KeyringDirectoryAccessView = {
  readonly directory: KeyringDirectoryView;
  readonly access: DashboardView;
};

export type KeyringDirectoryLoadState =
  | { readonly kind: KeyringDirectoryLoadKind.Loading }
  | { readonly kind: KeyringDirectoryLoadKind.Failed }
  | {
      readonly kind: KeyringDirectoryLoadKind.Ready;
      readonly view: KeyringDirectoryView;
    };

export class KeyringDirectoryReader {
  constructor(private readonly manager: NookVaultManager) {}
  async load(): Promise<
    Result<KeyringDirectoryAccessView, VaultStorageFailure>
  > {
    let request: ReturnType<
      NookVaultManager["keyring_directory_snapshot_request"]
    >;
    try {
      request = this.manager.keyring_directory_snapshot_request();
    } catch (failure) {
      return err(new NativeVaultStorageFailure(failure));
    }
    let snapshot: Awaited<ReturnType<typeof request.resolve>>;
    try {
      snapshot = await request.resolve();
    } catch (failure) {
      return err(new NativeVaultStorageFailure(failure));
    } finally {
      request.free();
    }
    try {
      const keyrings: KeyringDirectoryEntry[] = [];
      for (let index = 0; index < snapshot.length; index += 1) {
        const keyring = new NativeDirectoryKeyring(
          snapshot.keyring(index),
        ).read();
        if (keyring.isErr()) return err(keyring.error);
        keyrings.push(keyring.value);
      }
      const selection: KeyringDirectorySelection =
        snapshot.selectionKind === NookKeyringDirectorySelectionKind.Selected
          ? {
              kind: KeyringDirectorySelectionKind.Selected,
              keyringId: snapshot.selectedKeyringId,
            }
          : { kind: KeyringDirectorySelectionKind.Empty };
      const access = new NativeDeviceAccess(snapshot.device_access()).read();
      if (access.isErr()) return err(access.error);
      const directory: KeyringDirectoryView = { keyrings, selection };
      const view: KeyringDirectoryAccessView = {
        directory,
        access: access.value,
      };
      return ok(view);
    } catch (failure) {
      return err(new NativeVaultStorageFailure(failure));
    } finally {
      snapshot.free();
    }
  }
}
class NativeKeyringMember {
  constructor(private readonly member: NookKeyringMemberSnapshot) {}
  read(): Result<KeyringMemberView, VaultStorageFailure> {
    const member = this.member;
    try {
      const view: KeyringMemberView = {
        appId: member.appId,
        currentBrowser: member.currentBrowser,
        localProtection: member.localProtection,
        label:
          member.labelKind === NookKeyringMemberLabelKind.Known
            ? new KnownDashboardText(member.label())
            : new UnknownDashboardText(),
      };
      return ok(view);
    } catch (failure) {
      return err(new NativeVaultStorageFailure(failure));
    } finally {
      member.free();
    }
  }
}
class NativeAccessText {
  constructor(private readonly value: NookDeviceAccessText) {}
  read(): Result<DashboardText, VaultStorageFailure> {
    try {
      return ok(
        this.value.kind === NookDeviceAccessTextKind.Known
          ? new KnownDashboardText(this.value.value())
          : new UnknownDashboardText(),
      );
    } catch (failure) {
      return err(new NativeVaultStorageFailure(failure));
    } finally {
      this.value.free();
    }
  }
}
class NativeAccessTimestamp {
  constructor(private readonly value: NookPasskeyTimestampEvidence) {}
  read(): Result<DashboardTimestamp, VaultStorageFailure> {
    const value = this.value;
    try {
      if (value.kind === NookPasskeyTimestampEvidenceKind.Known) {
        const timestamp: DashboardTimestamp = {
          kind: DashboardTimestampKind.Known,
          value: value.value(),
        };
        return ok(timestamp);
      }
      const timestamp: DashboardTimestamp =
        value.kind === NookPasskeyTimestampEvidenceKind.NotYetObserved
          ? { kind: DashboardTimestampKind.NotYetObserved }
          : { kind: DashboardTimestampKind.Unavailable };
      return ok(timestamp);
    } catch (failure) {
      return err(new NativeVaultStorageFailure(failure));
    } finally {
      value.free();
    }
  }
}
class NativeVaultAccess {
  constructor(private readonly entry: NookDeviceVaultAccess) {}
  read(): Result<VaultAccessView, VaultStorageFailure> {
    const entry = this.entry;
    try {
      const verifiedAt = new NativeAccessText(entry.verifiedAt).read();
      if (verifiedAt.isErr()) return err(verifiedAt.error);
      const updatedAt = new NativeAccessText(entry.lastLocalUpdateAt).read();
      if (updatedAt.isErr()) return err(updatedAt.error);
      const view: VaultAccessView = {
        storeId: entry.storeId,
        label: entry.label,
        verified: entry.accessState === NookDeviceVaultAccessState.Verified,
        verifiedAt: verifiedAt.value,
        lastLocalUpdateAt: updatedAt.value,
      };
      return ok(view);
    } catch (failure) {
      return err(new NativeVaultStorageFailure(failure));
    } finally {
      entry.free();
    }
  }
}

type NativeVaultAccessEntries = readonly NookDeviceVaultAccess[];

class NativeVaultAccessList {
  constructor(private readonly entries: NativeVaultAccessEntries) {}
  read(): Result<VaultAccessView[], VaultStorageFailure> {
    const projected: VaultAccessView[] = [];
    let consumed = 0;
    try {
      for (const entry of this.entries) {
        consumed += 1;
        const value = new NativeVaultAccess(entry).read();
        if (value.isErr()) return err(value.error);
        projected.push(value.value);
      }
      return ok(projected);
    } finally {
      for (const entry of this.entries.slice(consumed)) entry.free();
    }
  }
}

type NativeKeyringMemberEntries = readonly NookKeyringMemberSnapshot[];

class NativeKeyringMembers {
  constructor(private readonly entries: NativeKeyringMemberEntries) {}
  read(): Result<KeyringMemberView[], VaultStorageFailure> {
    const projected: KeyringMemberView[] = [];
    let consumed = 0;
    try {
      for (const entry of this.entries) {
        consumed += 1;
        const value = new NativeKeyringMember(entry).read();
        if (value.isErr()) return err(value.error);
        projected.push(value.value);
      }
      return ok(projected);
    } finally {
      for (const entry of this.entries.slice(consumed)) entry.free();
    }
  }
}
class NativeDeviceAccess {
  constructor(private readonly snapshot: NookDeviceAccessSnapshot) {}
  read(): Result<DashboardView, VaultStorageFailure> {
    const snapshot = this.snapshot;
    try {
      const deviceId = new NativeAccessText(snapshot.deviceId).read();
      if (deviceId.isErr()) return err(deviceId.error);
      const credentialId = new NativeAccessText(snapshot.credentialId).read();
      if (credentialId.isErr()) return err(credentialId.error);
      const passkeyName = new NativeAccessText(snapshot.passkeyName).read();
      if (passkeyName.isErr()) return err(passkeyName.error);
      const providerLabel = new NativeAccessText(snapshot.providerLabel).read();
      if (providerLabel.isErr()) return err(providerLabel.error);
      const createdAt = new NativeAccessTimestamp(snapshot.createdAt).read();
      if (createdAt.isErr()) return err(createdAt.error);
      const lastUsedAt = new NativeAccessTimestamp(snapshot.lastUsedAt).read();
      if (lastUsedAt.isErr()) return err(lastUsedAt.error);
      const vaults = new NativeVaultAccessList(snapshot.vaults()).read();
      if (vaults.isErr()) return err(vaults.error);
      const view: DashboardView = {
        protection: snapshot.protection,
        keyringState: snapshot.keyringState,
        deviceId: deviceId.value,
        credentialId: credentialId.value,
        passkeyName: passkeyName.value,
        providerLabel: providerLabel.value,
        createdAt: createdAt.value,
        lastUsedAt: lastUsedAt.value,
        keeper: snapshot.keeper,
        vaults: vaults.value,
      };
      return ok(view);
    } catch (failure) {
      return err(new NativeVaultStorageFailure(failure));
    } finally {
      snapshot.free();
    }
  }
}
class NativeDirectoryKeyring {
  constructor(private readonly keyring: NookKeyringSnapshot) {}
  read(): Result<KeyringDirectoryEntry, VaultStorageFailure> {
    const keyring = this.keyring;
    try {
      const members = new NativeKeyringMembers(keyring.members()).read();
      if (members.isErr()) return err(members.error);
      const vaults = new NativeVaultAccessList(keyring.vaults()).read();
      if (vaults.isErr()) return err(vaults.error);
      const view: KeyringDirectoryEntry = {
        keyringId: keyring.keyringId,
        words: keyring.words(),
        label: keyring.label,
        localAccess: keyring.localAccess,
        setupState: keyring.setupState,
        pendingJoin: keyring.pendingJoin,
        keyKind: keyring.keyKind,
        members: members.value,
        vaults: vaults.value,
      };
      return ok(view);
    } catch (failure) {
      return err(new NativeVaultStorageFailure(failure));
    } finally {
      keyring.free();
    }
  }
}
