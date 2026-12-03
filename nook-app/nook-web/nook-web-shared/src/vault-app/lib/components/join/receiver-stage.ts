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
