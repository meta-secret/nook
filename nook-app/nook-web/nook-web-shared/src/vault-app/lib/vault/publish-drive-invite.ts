import type { NookPreparedDriveInvite } from "$app-wasm";
import { err, ok, type Result } from "neverthrow";
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
} from "$lib/runtime/storage-failure";
import type { KeyringControlModel } from "./keyring-control.svelte";

type DrivePublication = {
  readonly prepared: Pick<NookPreparedDriveInvite, "free" | "publish">;
  readonly sync: () => ReturnType<KeyringControlModel["syncWithMounts"]>;
  readonly current: () => boolean;
};

type DriveReceipt = {
  readonly code: string;
  readonly passphrase: string;
  readonly cleanupWarning: boolean;
};

/** A new Drive handoff must never replace the previous one before the
 * corresponding invitation is available in the synced keyring log. */
export async function publishDriveInvite({
  prepared,
  sync,
  current,
}: DrivePublication): Promise<Result<DriveReceipt, VaultStorageFailure>> {
  let consumed = false;
  try {
    const synced = await sync();
    if (synced.isErr()) return err(synced.error);
    if (!current())
      return err(
        new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged),
      );
    // The consuming WASM method takes ownership even on rejection.
    consumed = true;
    const receipt = await prepared.publish();
    try {
      const issued: DriveReceipt = {
        code: receipt.code,
        passphrase: receipt.passphrase,
        cleanupWarning: receipt.cleanupWarning,
      };
      return ok(issued);
    } finally {
      receipt.free();
    }
  } catch (failure) {
    return err(new NativeVaultStorageFailure(failure));
  } finally {
    if (!consumed) prepared.free();
  }
}
