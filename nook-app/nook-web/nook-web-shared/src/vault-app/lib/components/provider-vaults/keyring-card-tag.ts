/** Which words a keyring card's tag uses. */
export enum KeyringCardTag {
  /** How the keyring stands with this browser, as the recovery screen and
   * the access check say it. */
  Standing = "standing",
  /** What setup can do with it: member, not a member, join requested. */
  Setup = "setup",
}
