/** Local interaction state while Rust owns generation eligibility and storage. */
export enum CopyState {
  Offered,
  Copying,
  Failed,
}

export enum CleanupState {
  Available,
  Confirming,
  Removing,
  Completed,
}
