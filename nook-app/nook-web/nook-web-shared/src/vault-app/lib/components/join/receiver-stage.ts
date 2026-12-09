export enum ReceiverStage {
  Connect,
  Unavailable,
  SaveOffline,
  Saved,
}

export enum InviteDestination {
  Chooser = "chooser",
  Workspace = "workspace",
  Pending = "pending",
}

export enum ReceiverConnectionPhase {
  Idle = "idle",
  SignIn = "signIn",
  CheckAccount = "checkAccount",
  Connect = "connect",
}

export enum ReceiverTransferPhase {
  Rename = "rename",
  Sync = "sync",
  Open = "open",
}

/** Where joining this device is, shown as the receiver's sub-step progress. */
export enum ReceiverJoinStep {
  Link = 1,
  Protect = 2,
  Passphrase = 3,
  Cloud = 4,
  Sync = 5,
}
