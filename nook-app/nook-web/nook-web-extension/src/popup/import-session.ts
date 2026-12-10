import {
  VAULT_REVISION_CHANNEL,
  VaultRevisionAnnouncement,
} from '../lib/vault-revision-signal'

type ImportSessionRequest = {
  readonly hasCurrentDevice: () => Promise<boolean>
  readonly confirmed: () => void
  readonly ended: () => void
}

/** Once an import form loses its unlocked identity, it must be opened anew.
 * Only the extension's credential-free revision channel is observed here. */
export class ImportSession {
  constructor(private readonly request: ImportSessionRequest) {}

  follow(): () => void {
    const channel = new BroadcastChannel(VAULT_REVISION_CHANNEL)
    let following = true
    const end = (): void => {
      if (!following) return
      following = false
      this.request.ended()
    }
    const verify = async (): Promise<void> => {
      if (!following) return
      try {
        const current = await this.request.hasCurrentDevice()
        if (!following) return
        if (!current) {
          end()
          return
        }
        this.request.confirmed()
      } catch {
        end()
      }
    }
    const announced = (
      event: MessageEvent<VaultRevisionAnnouncement>,
    ): void => {
      switch (event.data) {
        case VaultRevisionAnnouncement.SessionChanged:
          end()
          break
        case VaultRevisionAnnouncement.Changed:
          void verify()
          break
      }
    }
    const checkVisible = (): void => {
      if (document.visibilityState === 'visible') void verify()
    }
    channel.addEventListener('message', announced)
    window.addEventListener('focus', verify)
    window.addEventListener('pagehide', end)
    document.addEventListener('visibilitychange', checkVisible)
    void verify()
    return () => {
      following = false
      window.removeEventListener('focus', verify)
      window.removeEventListener('pagehide', end)
      document.removeEventListener('visibilitychange', checkVisible)
      channel.removeEventListener('message', announced)
      channel.close()
    }
  }
}
