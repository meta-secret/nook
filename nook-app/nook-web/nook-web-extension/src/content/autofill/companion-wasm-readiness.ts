/** Loads the local companion only for interactions that require it. */
class CompanionWasmReadiness {
  // Pending pickers compare approvals synchronously during later scans.
  // Do not publish a picker unless that local matcher is available.
  async preparePicker(): Promise<boolean> {
    try {
      await this.wait()
      return true
    } catch {
      return false
    }
  }

  async wait(): Promise<void> {
    const { companionWasmReady } =
      await import('../../../../nook-web-shared/src/extension/companion-ready')
    await companionWasmReady
  }
}

export const companionWasmReadiness = new CompanionWasmReadiness()
