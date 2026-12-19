/** Provider standings that change the explanation beside a keyring tag. */
export enum InventoryStandingKind {
  Unchecked = "unchecked",
  DeviceKeyNotMember = "deviceKeyNotMember",
  OpenedByPasskey = "openedByPasskey",
}

/** What a cloud keyring's key tag says about using it on this browser. */
export enum InventoryTagStatus {
  /** This browser can open it now. */
  Ready = "ready",
  /** This browser asked to join and waits for approval. */
  Requested = "requested",
  /** Membership has not been checked for this listing. */
  Unchecked = "unchecked",
  /** This browser can ask to join. */
  NotJoined = "notJoined",
  /** Nothing to say. */
  None = "none",
}
