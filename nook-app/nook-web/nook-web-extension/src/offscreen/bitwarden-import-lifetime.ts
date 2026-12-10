enum ImportSessionState {
  Locked,
  Unlocked,
  ResettingVault,
}

/** Vault resets preserve an unlocked identity. A lock invalidates the whole session. */
export class BitwardenImportLifetime {
  private controller = new AbortController()
  private state = ImportSessionState.Locked

  constructor() {
    this.revoke()
  }

  activate(): void {
    this.revoke()
    this.controller = new AbortController()
    this.state = ImportSessionState.Unlocked
  }

  beginVaultReset(): void {
    if (this.state !== ImportSessionState.Unlocked) return
    this.state = ImportSessionState.ResettingVault
    this.controller.abort()
  }

  finishVaultReset(): void {
    if (this.state === ImportSessionState.ResettingVault) this.activate()
  }

  revoke(): void {
    this.state = ImportSessionState.Locked
    this.controller.abort()
  }

  get signal(): AbortSignal {
    return this.controller.signal
  }
}
