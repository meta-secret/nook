/** Only passive rescans may reuse a previously classified empty observation. */
export enum AuthenticationObservationPurpose {
  Fresh = 'fresh',
  PassiveScan = 'passive-scan',
}
