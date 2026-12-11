import type { NookFailure } from '$app-wasm'

/** A rejected WASM export. The text is deliberately unrelated to its cause. */
export class NookFailureFixture extends Error {
  constructor(override readonly cause: NookFailure) {
    super('unit-test-secret-that-must-not-be-logged')
    this.name = 'NookFailure'
  }

  static matching(cause: NookFailure) {
    return { name: 'NookFailure', cause }
  }

  static validation(
    detail: Extract<NookFailure, { kind: 'validation' }>['detail'],
  ) {
    const cause: NookFailure = { kind: 'validation', detail }
    return NookFailureFixture.matching(cause)
  }

  static s3Denied(): NookFailureFixture {
    const failure: NookFailure = {
      kind: 'provider',
      detail: {
        request: { kind: 's3', detail: 'objectList' },
        cause: {
          kind: 'answered',
          detail: { status: 403, meaning: 'forbidden' },
        },
      },
    }
    return new NookFailureFixture(failure)
  }

  static sentinelRequired(): NookFailureFixture {
    const failure: NookFailure = {
      kind: 'refusal',
      detail: { kind: 'sentinelCeremonyRequired' },
    }
    return new NookFailureFixture(failure)
  }
}
