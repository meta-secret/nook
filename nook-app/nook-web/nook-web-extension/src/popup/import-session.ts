import {
  VAULT_REVISION_CHANNEL,
  VaultRevisionAnnouncement,
} from '../lib/vault-revision-signal'

export enum ImportSessionStage {
  Checking = 'checking',
  Ready = 'ready',
  Ended = 'ended',
}

type ImportSessionRequest = {
  readonly hasCurrentDevice: () => Promise<boolean>
  readonly confirmed: () => void
  readonly ended: () => void
}

/** Once an import form loses its unlocked identity, it must be opened anew.
 * Only the extension's credential-free revision channel is observed here. */
export class ImportSession {
  private readonly lifetime = new AbortController()
  readonly signal = this.lifetime.signal

  constructor(private readonly request: ImportSessionRequest) {}

  readonly end = (): void => {
    if (this.signal.aborted) return
    this.lifetime.abort()
    this.request.ended()
  }

  follow(): () => void {
    const channel = new BroadcastChannel(VAULT_REVISION_CHANNEL)
    const verify = async (): Promise<void> => {
      if (this.signal.aborted) return
      try {
        const current = await this.request.hasCurrentDevice()
        if (this.signal.aborted) return
        if (!current) {
          this.end()
          return
        }
        this.request.confirmed()
      } catch {
        this.end()
      }
    }
    const announced = (
      event: MessageEvent<VaultRevisionAnnouncement>,
    ): void => {
      switch (event.data) {
        case VaultRevisionAnnouncement.PageChanged:
          break
        case VaultRevisionAnnouncement.SessionChanged:
          this.end()
          break
        case VaultRevisionAnnouncement.Changed:
          void verify()
          break
      }
    }
    const checkFocused = (): void => {
      void verify()
    }
    const checkVisible = (): void => {
      if (document.visibilityState === 'visible') void verify()
    }
    channel.addEventListener('message', announced)
    window.addEventListener('focus', checkFocused)
    window.addEventListener('pagehide', this.end)
    document.addEventListener('visibilitychange', checkVisible)
    void verify()
    return () => {
      this.lifetime.abort()
      window.removeEventListener('focus', checkFocused)
      window.removeEventListener('pagehide', this.end)
      document.removeEventListener('visibilitychange', checkVisible)
      channel.removeEventListener('message', announced)
      channel.close()
    }
  }
}
