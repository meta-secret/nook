/** The link a sync packet travels: from this device to the cloud, or on to
 *  the other devices. Each link carries its own packet. */
export enum SyncLeg {
  ToCloud = "to-cloud",
  FromCloud = "from-cloud",
}
