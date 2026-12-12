type AuthenticationGestureEvidence = Pick<Event, 'isTrusted'>

/** A browser event's provenance, borrowed only for the current interaction. */
export class AuthenticationGesture {
  constructor(private readonly event: AuthenticationGestureEvidence) {}

  get trusted(): boolean {
    return this.event.isTrusted
  }
}

export enum NamecheapWidgetDisplayEligibility {
  NotNamecheap = 'not-namecheap',
  AwaitingTrustedActivation = 'awaiting-trusted-activation',
  EligibleAfterTrustedActivation = 'eligible-after-trusted-activation',
  EligibleOnAuthenticationRoute = 'eligible-on-authentication-route',
}

type NamecheapWidgetDisplayRequest = {
  readonly hostname: string
  readonly pathname: string
}

/** Owns the narrow, page-lifetime activation required by Namecheap's login drawer. */
export class NamecheapWidgetDisplayGate {
  private activation =
    NamecheapWidgetDisplayEligibility.AwaitingTrustedActivation

  observeSignInGesture(gesture: AuthenticationGesture): void {
    if (!gesture.trusted) return
    this.activation =
      NamecheapWidgetDisplayEligibility.EligibleAfterTrustedActivation
  }

  observeDrawerActivation(event: MouseEvent): boolean {
    if (!new AuthenticationGesture(event).trusted) return false
    const target = event.target
    if (!(target instanceof Element)) return false
    const control = target.closest(
      'a, button, input[type="button"], input[type="submit"], [role="button"]',
    )
    if (!(control instanceof HTMLElement)) return false
    const label =
      control instanceof HTMLInputElement ? control.value : control.textContent
    if (label?.trim().toLowerCase() !== 'sign in') return false
    this.observeSignInGesture(new AuthenticationGesture(event))
    return true
  }

  eligibility({
    hostname,
    pathname,
  }: NamecheapWidgetDisplayRequest): NamecheapWidgetDisplayEligibility {
    const isNamecheap =
      hostname === 'namecheap.com' || hostname.endsWith('.namecheap.com')
    if (!isNamecheap) return NamecheapWidgetDisplayEligibility.NotNamecheap
    // The standalone OTP document has no login drawer to activate. This only
    // permits the scan; Rust still recognizes the fields and authorizes Pilot.
    switch (pathname.toLowerCase()) {
      case '/twofa/totp':
      case '/twofa/totp/':
        return NamecheapWidgetDisplayEligibility.EligibleOnAuthenticationRoute
    }
    if (pathname.toLowerCase().startsWith('/myaccount/login'))
      return NamecheapWidgetDisplayEligibility.EligibleOnAuthenticationRoute
    return this.activation
  }
}

/** A display-only ordinal; it never contains a saved credential. */
export class SavedOptionOrdinal {
  readonly label: string

  constructor(index: number) {
    this.label = String(index + 1)
  }
}
