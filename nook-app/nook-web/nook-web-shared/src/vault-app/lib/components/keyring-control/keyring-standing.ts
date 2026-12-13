import type { KeyringControlSnapshot } from "$app-wasm";

/** Typed questions about the current installation's keyring standing. */
export class KeyringStandingPresentation {
  constructor(private readonly snapshot: KeyringControlSnapshot | false) {}

  private is(standing: KeyringControlSnapshot["standing"]): boolean {
    return this.snapshot !== false && this.snapshot.standing === standing;
  }

  isMember(): boolean {
    return this.is("member");
  }

  isRevoked(): boolean {
    return this.is("revoked");
  }

  isPendingJoin(): boolean {
    return this.is("pendingJoin");
  }
}
