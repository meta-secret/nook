/** Deterministic WebAuthn PRF mock used by browser-flow tests. */
export function installMockPasskeyRuntime() {
  // The first credential stays stable across tabs. Additional registrations
  // on this page have distinct IDs, handles and PRF results so switching
  // keyrings must request the correct credential.
  const handles = new Map<string, Uint8Array<ArrayBuffer>>()
  const firstId = Uint8Array.from({ length: 32 }, (_, index) => index + 1)
  let credentialId = firstId
  let userHandle = Uint8Array.from({ length: 32 }, (_, index) => 0xf0 - index)
  if (window.name.startsWith('nook-e2e-passkey:')) {
    const parsed: unknown = JSON.parse(
      window.name.slice('nook-e2e-passkey:'.length),
    )
    if (!Array.isArray(parsed)) {
      throw new Error('Persisted e2e passkey handle was not an array.')
    }
    const values: number[] = []
    for (const value of parsed) {
      if (typeof value !== 'number') {
        throw new Error('Persisted e2e passkey handle contained invalid data.')
      }
      values.push(value)
    }
    userHandle = Uint8Array.from(values)
  }
  const isUint8Array = (source: unknown): boolean =>
    ArrayBuffer.isView(source) &&
    Object.prototype.toString.call(source) === '[object Uint8Array]'
  const saveUserHandle = () => {
    window.name = `nook-e2e-passkey:${JSON.stringify(Array.from(userHandle))}`
  }
  const derive = (source: ArrayBuffer | ArrayBufferView) => {
    const bytes = ArrayBuffer.isView(source)
      ? new Uint8Array(source.buffer, source.byteOffset, source.byteLength)
      : new Uint8Array(source)
    const mask = 0xa4 ^ new DataView(credentialId.buffer).getUint8(0)
    return Uint8Array.from(bytes, (byte) => byte ^ mask).buffer
  }
  const bytesFrom = (source: ArrayBuffer | ArrayBufferView) =>
    ArrayBuffer.isView(source)
      ? Uint8Array.from(
          new Uint8Array(source.buffer, source.byteOffset, source.byteLength),
        )
      : Uint8Array.from(new Uint8Array(source))
  enum PrfRequestKind {
    NoInput = 'no-input',
    Input = 'input',
  }
  type PrfRequest =
    | { kind: PrfRequestKind.NoInput }
    | { kind: PrfRequestKind.Input; value: ArrayBuffer | ArrayBufferView }
  const result = (
    prfRequest: PrfRequest,
    enabled: boolean,
    registration: boolean,
  ) => {
    const prfOutput =
      prfRequest.kind === PrfRequestKind.Input
        ? derive(prfRequest.value)
        : new ArrayBuffer(0)
    const authenticatorData = new Uint8Array(53)
    const signature = new Uint8Array(72)
    authenticatorData[32] = registration ? 0x5d : 0x1d
    signature.fill(registration ? 0x3d : 0x4d)
    if (registration) authenticatorData.fill(1, 37, 53)
    if (prfRequest.kind === PrfRequestKind.Input) {
      Object.assign(window, {
        __nookE2eLastPrfOutput: btoa(
          String.fromCharCode(...new Uint8Array(prfOutput)),
        ),
      })
    }
    return {
      id: btoa(String.fromCharCode(...credentialId))
        .replaceAll('+', '-')
        .replaceAll('/', '_')
        .replaceAll('=', ''),
      rawId: credentialId.buffer.slice(0),
      type: 'public-key',
      authenticatorAttachment: 'platform',
      response: {
        userHandle: userHandle.buffer.slice(0),
        authenticatorData: authenticatorData.buffer,
        signature: signature.buffer,
        getAuthenticatorData: () => authenticatorData.buffer,
        getTransports: () => (registration ? ['internal', 'hybrid'] : []),
      },
      getClientExtensionResults: () => {
        switch (prfRequest.kind) {
          case PrfRequestKind.NoInput:
            return {}
          case PrfRequestKind.Input:
            return {
              prf: {
                enabled,
                results: { first: prfOutput },
              },
            }
        }
      },
    }
  }
  const publicKeyCredential = {
    [Symbol.hasInstance]: (candidate: unknown) =>
      !!candidate &&
      typeof candidate === 'object' &&
      'type' in candidate &&
      candidate.type === 'public-key',
    signalCurrentUserDetails: async (details: {
      displayName?: string
      name?: string
      rpId?: string
      userId?: ArrayBuffer | ArrayBufferView
    }) => {
      localStorage.setItem(
        'nook_e2e_passkey_label',
        ((v) => (v ? v : ''))(
          ((...[v = details.name]) => v)(details.displayName),
        ),
      )
      localStorage.setItem(
        'nook_e2e_passkey_signal_rp_id',
        ((v) => (v ? v : ''))(details.rpId),
      )
      if (details.userId) {
        localStorage.setItem(
          'nook_e2e_passkey_signal_user_id',
          JSON.stringify(Array.from(bytesFrom(details.userId))),
        )
      }
    },
  }
  Object.defineProperty(window, 'PublicKeyCredential', {
    configurable: true,
    value: publicKeyCredential,
  })
  class MockCredentialsContainer {
    async create(options: {
      publicKey?: {
        challenge?: ArrayBuffer | ArrayBufferView
        user?: {
          displayName?: string
          id?: ArrayBuffer | ArrayBufferView
          name?: string
        }
        extensions?: {
          prf?: { eval?: { first?: ArrayBuffer | ArrayBufferView } }
        }
      }
    }) {
      const mode = localStorage.getItem('nook_e2e_passkey_mode')
      if (mode === 'cancel') {
        throw new DOMException(
          'The operation was cancelled.',
          'NotAllowedError',
        )
      }
      if (mode === 'delayed-cancel') {
        await new Promise((resolve) => window.setTimeout(resolve, 100))
        throw new DOMException(
          'The operation was cancelled.',
          'NotAllowedError',
        )
      }
      if (mode === 'not-supported-error') {
        throw new DOMException(
          'The requested public-key algorithm is not supported.',
          'NotSupportedError',
        )
      }
      if (mode === 'security-error') {
        throw new DOMException('This is an invalid domain.', 'SecurityError')
      }
      const createdUserHandle = options.publicKey?.user?.id
      if (!isUint8Array(options.publicKey?.challenge)) {
        throw new TypeError('WebAuthn creation challenge must be binary')
      }
      if (!isUint8Array(createdUserHandle)) {
        throw new TypeError('WebAuthn creation user id must be binary')
      }
      if (createdUserHandle) {
        userHandle = bytesFrom(createdUserHandle)
        credentialId = firstId.map((byte) => byte + handles.size)
        handles.set(credentialId.join(','), userHandle)
        saveUserHandle()
      }
      const [passkeyLabel = options.publicKey?.user?.name] = [
        options.publicKey?.user?.displayName,
      ]
      localStorage.setItem(
        'nook_e2e_passkey_label',
        ((v) => (v ? v : ''))(passkeyLabel),
      )
      const first = options.publicKey?.extensions?.prf?.eval?.first
      if (first && !isUint8Array(first)) {
        throw new TypeError('WebAuthn creation PRF input must be binary')
      }
      const prfRequest: PrfRequest = first
        ? { kind: PrfRequestKind.Input, value: first }
        : { kind: PrfRequestKind.NoInput }
      return result(prfRequest, mode !== 'unsupported', true)
    }
    private selectCredential(requested: PublicKeyCredentialDescriptor) {
      switch (handles.size) {
        case 0: // Synced or pre-existing single credential.
        case 1:
          return
      }
      const id = bytesFrom(requested.id)
      const handle = handles.get(id.join(','))
      switch (true) {
        case handle instanceof Uint8Array:
          credentialId = id
          userHandle = handle
          return
        default:
          throw new DOMException('No matching passkey.', 'NotAllowedError')
      }
    }
    async get(options: {
      publicKey?: {
        allowCredentials?: PublicKeyCredentialDescriptor[]
        challenge?: ArrayBuffer | ArrayBufferView
        extensions?: {
          prf?: {
            eval?: { first?: ArrayBuffer | ArrayBufferView }
            evalByCredential?: Record<
              string,
              { first?: ArrayBuffer | ArrayBufferView }
            >
          }
        }
      }
    }) {
      // "hold" keeps the prompt open, as a person reading Touch ID does,
      // until the test clears the mode.
      while (localStorage.getItem('nook_e2e_passkey_mode') === 'hold') {
        await new Promise((resolve) => window.setTimeout(resolve, 50))
      }
      const mode = localStorage.getItem('nook_e2e_passkey_mode')
      if (mode === 'cancel') {
        throw new DOMException(
          'The operation was cancelled.',
          'NotAllowedError',
        )
      }
      const requested = options.publicKey?.allowCredentials?.at(0)
      switch (requested?.type) {
        case 'public-key':
          this.selectCredential(requested)
          break
      }
      const prf = options.publicKey?.extensions?.prf
      if (!isUint8Array(options.publicKey?.challenge)) {
        throw new TypeError('WebAuthn request challenge must be binary')
      }
      const [
        first = Object.values(((v) => (v ? v : {}))(prf?.evalByCredential))[0]
          ?.first,
      ] = [prf?.eval?.first]
      if (first && !isUint8Array(first)) {
        throw new TypeError('WebAuthn request PRF input must be binary')
      }
      // Website passkey assertions can omit PRF; extension device requests
      // still supply it and retain the strict binary check above.
      // A credential that accepted PRF during registration keeps supporting
      // it when it is used to unlock the vault. Returning `false` here makes
      // the browser boundary reject an otherwise valid PRF result.
      const prfRequest: PrfRequest = first
        ? { kind: PrfRequestKind.Input, value: first }
        : { kind: PrfRequestKind.NoInput }
      return result(prfRequest, mode !== 'unsupported', false)
    }
  }
  const credentials = new MockCredentialsContainer()
  Object.defineProperty(window, '__nookE2ePasskeyMockGet', {
    configurable: true,
    value: credentials.get,
  })
  const availability: PropertyDescriptor = {
    configurable: true,
    get() {
      switch (localStorage.getItem('nook_e2e_passkey_mode') === 'unavailable') {
        case true:
          return
        case false:
          return credentials
      }
    },
  }
  Object.defineProperty(navigator, 'credentials', availability)
}
