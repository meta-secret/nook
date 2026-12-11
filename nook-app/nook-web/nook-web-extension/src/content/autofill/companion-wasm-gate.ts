import { Effect } from 'effect'
import { RuntimePageKind } from '../../lib/simple-vault-runtime'

export interface AutofillStartupRequest {
  readonly target: EventTarget
  readonly check: () => Promise<RuntimePageKind>
  readonly capture: EventListener
  readonly start: () => void
  readonly discard: () => void
}

/** The vault URL decision already waits for the offscreen companion runtime. */
export class AutofillStartup {
  private static readonly intents = ['submit', 'click', 'keydown'] as const
  constructor(private readonly request: AutofillStartupRequest) {}

  run(): Promise<RuntimePageKind> {
    const { target, capture, check } = this.request
    // Native submissions must reach capture even during a cold worker start.
    for (const name of AutofillStartup.intents)
      target.addEventListener(name, capture, true)
    return Effect.runPromise(
      Effect.promise(check).pipe(Effect.map(this.activate.bind(this))),
    )
  }

  private activate(page: RuntimePageKind): RuntimePageKind {
    switch (page) {
      case RuntimePageKind.Website:
        this.request.start()
        return page
      case RuntimePageKind.Vault:
      case RuntimePageKind.Unavailable:
        for (const name of AutofillStartup.intents)
          this.request.target.removeEventListener(
            name,
            this.request.capture,
            true,
          )
        this.request.discard()
        return page
    }
  }
}
