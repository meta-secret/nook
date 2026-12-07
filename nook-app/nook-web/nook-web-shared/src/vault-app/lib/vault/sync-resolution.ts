import {
  NativeVaultStorageFailure,
  VaultStorageFailureKind,
  VaultStorageFailure as StorageOperationFailure,
} from "$lib/runtime/storage-failure";
import { err as storageErr, ok as storageOk, type Result } from "neverthrow";
import { VaultChangeOutcome } from "$lib/vault/vault-change-outcome";

import { I18N_KEYS } from "../../../generated/i18n-keys";
import type { SyncActionsContext } from "$lib/vault/action-contexts";
import type { ProjectionConflictRefreshSnapshot } from "$lib/vault/action-contexts";
import type { NookReplacementConflict, NookSecurityConflict } from "$app-wasm";

export interface ReplacementConflictResolution {
  readonly observed: NookReplacementConflict;
  readonly chosenSecretId: string;
}

/** Owns browser orchestration for one sync resolution context. */
export class SyncConflictActions {
  constructor(private readonly state: SyncActionsContext) {}

  private sessionGuard(): () => boolean {
    const state = this.state;
    const epoch = state.sessionEpoch;
    const vault = state.activeVault;
    const manager = state.admitManager();
    const authenticated = state.isAuthenticated;
    return () => {
      const current = state.admitManager();
      return (
        !state.localDataDeletionStarted &&
        state.sessionEpoch === epoch &&
        state.activeVault === vault &&
        state.isAuthenticated === authenticated &&
        manager.isOk() &&
        current.isOk() &&
        current.value === manager.value
      );
    };
  }

  async resolveReplacementConflict({
    observed,
    chosenSecretId,
  }: ReplacementConflictResolution): Promise<void> {
    const state = this.state;
    if (
      !state.hasManager ||
      !state.isAuthenticated ||
      state.isSaving ||
      !state.replacementConflicts.includes(observed)
    )
      return;
    const current = this.sessionGuard();
    state.isSaving = true;
    state.errorMsg = "";
    try {
      const raw = await state.enqueueStorage(async () => {
        // Replacing the dialog frees its previous WASM handles. Only clone
        // the exact observation that is still mounted at queue admission.
        if (!current() || !state.replacementConflicts.includes(observed))
          return storageErr(
            new StorageOperationFailure(
              VaultStorageFailureKind.GenerationChanged,
            ),
          );
        const admittedManager = state.admitManager();
        if (admittedManager.isErr()) return storageErr(admittedManager.error);
        try {
          await admittedManager.value.resolve_projection_conflict(
            observed.snapshot(),
            chosenSecretId,
          );
          return storageOk(VaultChangeOutcome.Completed);
        } catch (nativeFailure) {
          return storageErr(new NativeVaultStorageFailure(nativeFailure));
        }
      });
      if (!current()) return;
      if (raw.isErr()) {
        if (raw.error instanceof NativeVaultStorageFailure) {
          // A newer projection can invalidate the displayed choice. Show
          // the current branches for review, never replay the user's click.
          const refreshed = await state.refreshReplacementConflicts();
          if (!current()) return;
          if (refreshed.isErr()) {
            state.errorMsg = state.t(refreshed.error.translationKey);
            return;
          }
        }
        state.errorMsg = state.t(raw.error.translationKey);
        return;
      }
      const secretRefresh1 = await state.refreshSecretsFromSession();
      if (!current()) return;
      if (secretRefresh1.isErr()) {
        state.errorMsg = state.t(secretRefresh1.error.translationKey);
        return;
      }
      const conflicts = await state.refreshReplacementConflicts();
      if (!current()) return;
      if (conflicts.isErr()) {
        state.errorMsg = state.t(conflicts.error.translationKey);
        return;
      }
      const synchronized = await state.runFanOutSyncAfterLocalSave();
      if (!current()) return;
      if (synchronized.isErr()) {
        state.errorMsg = state.t(synchronized.error.translationKey);
        return;
      }
      state.showSuccess(state.t(I18N_KEYS.ToastsSecretConflictResolved));
    } catch (error) {
      if (current())
        state.errorMsg = state.t(
          new NativeVaultStorageFailure(error).translationKey,
        );
    } finally {
      state.isSaving = false;
    }
  }

  async refreshReplacementConflicts(): Promise<
    Result<ProjectionConflictRefreshSnapshot, StorageOperationFailure>
  > {
    const state = this.state;
    if (!state.hasManager) {
      state.clearProjectionConflicts();
      const emptySnapshot: ProjectionConflictRefreshSnapshot = {
        replacementConflictCount: 0,
        securityConflictCount: 0,
      };
      return storageOk(emptySnapshot);
    }
    const current = this.sessionGuard();
    const replaced = () =>
      new StorageOperationFailure(VaultStorageFailureKind.GenerationChanged);
    const snapshot = await state.enqueueStorage(async () => {
      if (!current()) return storageErr(replaced());
      const manager = state.admitManager();
      if (manager.isErr()) return storageErr(manager.error);
      let conflicts: NookReplacementConflict[] = [];
      try {
        if (!manager.value.event_log_mode()) {
          const conflictsSnapshot: Parameters<
            typeof state.replaceProjectionConflicts
          >[0] = {
            replacementConflicts: conflicts,
            securityConflicts: [] as NookSecurityConflict[],
          };
          return storageOk(conflictsSnapshot);
        }
        conflicts = await manager.value.list_projection_conflicts();
        if (!current()) {
          for (const conflict of conflicts) conflict.free();
          return storageErr(replaced());
        }
        const securityConflicts =
          await manager.value.list_projection_security_conflicts();
        const conflictsSnapshot: Parameters<
          typeof state.replaceProjectionConflicts
        >[0] = {
          replacementConflicts: conflicts,
          securityConflicts,
        };
        return storageOk(conflictsSnapshot);
      } catch (failure) {
        for (const conflict of conflicts) conflict.free();
        return storageErr(new NativeVaultStorageFailure(failure));
      }
    });
    if (snapshot.isErr()) return storageErr(snapshot.error);
    if (!current()) {
      for (const item of snapshot.value.replacementConflicts) item.free();
      for (const item of snapshot.value.securityConflicts) item.free();
      return storageErr(replaced());
    }
    state.replaceProjectionConflicts(snapshot.value);
    const refreshedSnapshot: ProjectionConflictRefreshSnapshot = {
      replacementConflictCount: snapshot.value.replacementConflicts.length,
      securityConflictCount: snapshot.value.securityConflicts.length,
    };
    return storageOk(refreshedSnapshot);
  }
}
