/** Only one part of the setup illustration can be open at a time. */
export enum SetupDetail {
  Closed = "closed",
  Help = "help",
  Device = "device",
  Others = "others",
}

export type LocationTopic = SetupDetail.Device | SetupDetail.Others;

/** The part of the diagram that the visible setup task concerns. */
export enum SetupDiagramTarget {
  Device = "device",
  Cloud = "cloud",
  Others = "others",
}
