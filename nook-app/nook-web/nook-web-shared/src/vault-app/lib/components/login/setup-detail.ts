/** Only one part of the setup illustration can be open at a time. */
export enum SetupDetail {
  Closed = "closed",
  Help = "help",
  HelpOffline = "help-offline",
  Device = "device",
  Cloud = "cloud",
  Others = "others",
}

export type LocationTopic =
  | SetupDetail.Device
  | SetupDetail.Cloud
  | SetupDetail.Others;

/** Examples in the illustration never alter sync settings. */
export enum SyncExample {
  Drive = "drive",
  S3 = "s3",
  Offline = "offline",
}
