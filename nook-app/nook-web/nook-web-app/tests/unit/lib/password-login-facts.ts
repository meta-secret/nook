import type { AuthenticationPageObservationFacts } from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'

const login = {
  sourceOrigin: 'https://example.test',
  formIdentity: 'sign-in',
  destinationIdentity: 'https://example.test/login',
}

/** A password sign-in form with a single observed submit button. */
export const passwordLoginFacts: AuthenticationPageObservationFacts = {
  fields: {
    usernameFieldCount: 1,
    currentPasswordFieldCount: 1,
    newPasswordFieldCount: 0,
    genericPasswordFieldCount: 0,
    oneTimeCodeFieldCount: 0,
    actionablePasswordFieldCount: 1,
    readonlyPasswordFieldCount: 0,
  },
  ceremony: {
    oneTimeCodeHandlerSignals: [],
    authenticationContext: { ...login, authenticationUsername: 'explicit' },
    manualCheckpoint: 'absent',
    implicitSubmissionMethod: 'post',
    advanceControl: 'absent',
  },
  authenticator: {
    authenticatorSetup: 'absent',
    backupCodesCopy: '',
    detailedPasskeyControl: { kind: 'absent' },
    passkeyAccountAvailability: 'unavailable',
    matchingPasskeyAccountCount: 0,
  },
  credentialSubmission: {
    kind: 'observed',
    facts: { ...login, actionability: 'actionable', method: 'post' },
  },
  detailedAdvanceControl: {
    kind: 'observed',
    observations: [
      {
        ...login,
        actionability: 'actionable',
        ownership: 'owned-form',
        semantics: 'semantic-submit',
        authenticationUsername: 'explicit',
        passwordFieldCount: 1,
        newPasswordFieldCount: 0,
        oneTimeCodeFieldCount: 0,
        semanticSubmitControlCount: 1,
        label: 'Sign in',
        machineIdentity: 'submit-login',
        submissionMethod: 'post',
        submissionDestinationSource: 'authored',
      },
    ],
  },
}
