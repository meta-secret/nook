/** Only one part of the setup illustration can be open at a time. */
export enum SetupDetail {
  Closed = "closed",
  Help = "help",
  Device = "device",
  Others = "others",
}

export type LocationTopic = SetupDetail.Device | SetupDetail.Others;

export enum SyncPreview {
  Idle = "idle",
  Offline = "offline",
  Sending = "sending",
}
