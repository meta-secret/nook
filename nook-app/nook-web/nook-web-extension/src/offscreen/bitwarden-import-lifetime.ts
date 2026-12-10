/** A device lock invalidates all imports admitted in the currently unlocked session. */
export class BitwardenImportLifetime {
  private controller = new AbortController()

  constructor() {
    this.revoke()
  }

  activate(): void {
    this.revoke()
    this.controller = new AbortController()
  }

  revoke(): void {
    this.controller.abort()
  }

  get signal(): AbortSignal {
    return this.controller.signal
  }
}
