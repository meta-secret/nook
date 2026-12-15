/** Only one part of the setup illustration can be open at a time. */
export enum SetupDetail {
  Closed = "closed",
  Help = "help",
  Device = "device",
  Others = "others",
}

export type LocationTopic = SetupDetail.Device | SetupDetail.Others;

/** Examples in the illustration never alter sync settings. */
export enum SyncExample {
  Cloud = "cloud",
  Offline = "offline",
}
