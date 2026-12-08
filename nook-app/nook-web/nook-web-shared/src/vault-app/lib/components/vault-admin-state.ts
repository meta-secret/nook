import type { StoreId } from "$app-wasm";

export enum VaultLabelEditorKind {
  Closed = "closed",
  Editing = "editing",
}

export type VaultLabelEditor =
  | { kind: VaultLabelEditorKind.Closed }
  | { kind: VaultLabelEditorKind.Editing; storeId: StoreId };

export enum VaultRenameOperationKind {
  Idle = "idle",
  Renaming = "renaming",
}

export type VaultRenameOperation =
  | { kind: VaultRenameOperationKind.Idle }
  | { kind: VaultRenameOperationKind.Renaming; storeId: StoreId };
