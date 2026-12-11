import { mockOffscreenProvider, type PausedRequest } from './offscreen-provider'

export const fixtureAccount = {
  email: 'alice@example.com',
  clientId: 'user.7bdd08a2-280d-4dd0-8c5f-1987b22c3010',
  otherClientId: 'user.91b5997c-c1fb-4315-a99c-42c27d6e9fb0',
  clientSecret: 'synthetic-client-secret',
  masterPassword: 'test-vault-password',
}
const fixtureToken = 'synthetic-vault-access-token'
const identity = 'https://identity.bitwarden.com'
const sync = 'https://api.bitwarden.com/sync?excludeDomains=true'

function fixtureResponse(
  request: PausedRequest['request'],
  encryptedSync: string,
) {
  const { method, url, postData: body = '' } = request
  if (JSON.stringify(request).includes(fixtureAccount.masterPassword)) {
    throw new Error('Provider request included the local unlock password')
  }
  if (url === identity + '/connect/token' && method === 'POST') {
    const form = new URLSearchParams(body)
    if (
      form.get('grant_type') === 'client_credentials' &&
      form.get('scope') === 'api' &&
      (form.get('client_id') === fixtureAccount.clientId ||
        form.get('client_id') === fixtureAccount.otherClientId) &&
      form.get('client_secret') === fixtureAccount.clientSecret
    ) {
      return JSON.stringify({
        access_token: fixtureToken,
        token_type: 'Bearer',
      })
    }
  }
  if (url === identity + '/accounts/prelogin/password' && method === 'POST') {
    if (
      new Headers(request.headers).has('authorization') ||
      JSON.stringify(request.headers).includes(fixtureAccount.clientSecret)
    ) {
      throw new Error('Prelogin included credentials')
    }
    if (body === JSON.stringify({ email: fixtureAccount.email })) {
      return JSON.stringify({
        kdfSettings: { kdfType: 0, iterations: 100000 },
        salt: fixtureAccount.email,
      })
    }
  }
  if (url === sync && method === 'GET') {
    const headers = new Headers(request.headers)
    if (headers.get('authorization') === 'Bearer ' + fixtureToken)
      return encryptedSync
  }
  throw new Error('Unexpected provider request')
}

export function mockOffscreenBitwarden(options: {
  userDataDir: string
  extensionId: string
  encryptedSync: string
}) {
  return mockOffscreenProvider({
    ...options,
    respond: (request) => fixtureResponse(request, options.encryptedSync),
  })
}
