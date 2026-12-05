import { authenticationAdvanceControlSelector } from '../../../../nook-web-shared/src/extension/authentication-control-selectors'
import { PageInputRendering } from '../../../../nook-web-shared/src/extension/authentication-input-surface'
import { authenticationSubmissionControls } from '../../../../nook-web-shared/src/extension/password-form-submission-controls'
import {
  PasswordFormScopeKind,
  passwordFieldDiscovery,
  passwordFormInteraction,
} from '../../../../nook-web-shared/src/extension/password-forms'
import { focusedCredentialInteraction } from './focused-credential-interaction'
import {
  AuthenticatorPickerKind,
  LoginChecklistMountKind,
  LoginPickerKind,
  SaveOfferDisplayKind,
  SavePageWatchKind,
  WidgetHostKind,
  WidgetSelectionAdmission,
  WidgetWorkflowRootKind,
  pickerState,
  saveOfferState,
  widgetState,
} from './state'

type ScanHints = Parameters<
  typeof passwordFormInteraction.prepareCompanionWorkflowPolicies
>[0]
type MountedLogin = {
  readonly host: HTMLElement
  readonly form: HTMLFormElement
  readonly dependencies: readonly Element[]
  readonly focused: Element | false
  readonly route: string
  readonly preparation: number
  readonly surface: WidgetWorkflowRootKind
}

function idle(): boolean {
  return (
    !widgetState.dismissed &&
    widgetState.selectionAdmission() === WidgetSelectionAdmission.Available &&
    widgetState.googleLoginContinuation.idle &&
    (widgetState.loginChecklist.kind === LoginChecklistMountKind.Unmounted ||
      widgetState.loginChecklist.progress.canRetainPassiveSurface) &&
    pickerState.login.kind === LoginPickerKind.Closed &&
    pickerState.authenticator.kind === AuthenticatorPickerKind.Closed &&
    !saveOfferState.confirmationActive &&
    saveOfferState.display.kind === SaveOfferDisplayKind.Hidden &&
    saveOfferState.watch.kind === SavePageWatchKind.Idle
  )
}

function loginSurface(): MountedLogin | false {
  const { host, renderedWorkflowRoot } = widgetState
  const form = document.forms[0]
  // A history entry ID changes on replaceState too, without retaining URL tokens.
  const route =
    window.navigation?.currentEntry?.id ||
    (!location.search && !location.hash && location.pathname)
  if (
    !route ||
    !idle() ||
    host.kind !== WidgetHostKind.Attached ||
    !host.mountedElement.isConnected ||
    document.forms.length !== 1 ||
    !form ||
    passwordFieldDiscovery.pageHasManualCheckpoint(document) ||
    passwordFieldDiscovery.pageHasPasskeyControl(document)
  )
    return false
  if (renderedWorkflowRoot.kind === WidgetWorkflowRootKind.Assigned) {
    const { formScope } = renderedWorkflowRoot.observation
    if (
      formScope.kind !== PasswordFormScopeKind.Owned ||
      formScope.owner !== form
    )
      return false
  } else if (!focusedCredentialInteraction.canRetainPassiveSurface())
    return false
  const inputs = Array.from(document.querySelectorAll('input'))
  const visibleInputs = inputs.filter((field) => field.type !== 'hidden')
  const query: Parameters<typeof passwordFieldDiscovery.findUsernameFields>[0] =
    { root: document }
  if (
    inputs.some((field) => field.form !== form) ||
    visibleInputs.length !== 2 ||
    visibleInputs.some(
      (field) =>
        passwordFieldDiscovery.inputRendering(field) !==
          PageInputRendering.Rendered ||
        authenticationSubmissionControls.controlIsInert(field),
    ) ||
    passwordFieldDiscovery.findUsernameFields(query).length !== 1 ||
    passwordFieldDiscovery.findPasswordFields(query).length !== 1 ||
    passwordFieldDiscovery.findOneTimeCodeFields(query).length !== 0
  )
    return false
  const dependencies: Element[] = [form]
  const controls: HTMLElement[] = []
  for (const control of document.querySelectorAll<HTMLElement>(
    'input,' + authenticationAdvanceControlSelector,
  )) {
    if (control instanceof HTMLInputElement && control.type === 'hidden') {
      dependencies.push(control)
      continue
    }
    const scope =
      authenticationSubmissionControls.associatedAuthenticationForm(control)
    if (scope.kind === PasswordFormScopeKind.Unowned) {
      if (passwordFieldDiscovery.isLoginAdvanceControl(control)) return false
      continue
    }
    if (
      scope.owner !== form ||
      authenticationSubmissionControls.controlIsInert(control)
    )
      return false
    controls.push(control)
    dependencies.push(control)
  }
  // The comparison deliberately excludes multiple candidate actions: policy
  // input de-duplication would otherwise hide a duplicate or reordering.
  if (controls.length !== 3) return false
  for (const control of controls) {
    if (
      control instanceof HTMLInputElement ||
      control instanceof HTMLButtonElement
    )
      dependencies.push(...(control.labels || []))
    for (const id of control.getAttribute('aria-labelledby')?.split(/\s+/u) ||
      []) {
      const label = document.getElementById(id)
      if (!label) return false
      dependencies.push(label)
    }
  }
  return {
    host: host.mountedElement,
    form,
    dependencies,
    focused: document.activeElement || false,
    route,
    preparation: passwordFormInteraction.completedWorkflowPreparation,
    surface: renderedWorkflowRoot.kind,
  }
}

/** One passive presentation comparison, independent of disclosure or fill approval. */
export class PassiveLoginScan {
  private mounted: MountedLogin | false = false
  private previous: MountedLogin | false
  private readonly classification = passwordFieldDiscovery.nextClassification
  private hints: ScanHints | false = false
  private delivered = false
  private preparation = 0

  constructor(prior: PassiveLoginScan | false) {
    this.previous = prior && prior.mounted
  }

  allowsMutation(records: readonly MutationRecord[]): boolean {
    const mount = this.mounted
    if (!mount || !idle()) return false
    return records.every((record) => {
      const target =
        record.target instanceof Element
          ? record.target
          : record.target.parentElement
      if (
        !target ||
        target.closest('label, legend, h1,h2,h3,h4,h5,h6,[role="heading"]') ||
        mount.dependencies.some(
          (node) => node.contains(target) || target.contains(node),
        )
      )
        return false
      switch (record.type) {
        case 'attributes':
          return (
            record.attributeName === 'class' || record.attributeName === 'style'
          )
        case 'characterData':
          return true
        case 'childList':
          return [...record.removedNodes, ...record.addedNodes].every(
            (node) => node instanceof Text,
          )
      }
    })
  }

  observe(hints: ScanHints): void {
    this.preparation = passwordFormInteraction.nextWorkflowPreparation
    if (
      hints.authenticatorSetupHint === 'absent' &&
      !hints.backupCodesHint &&
      passwordFieldDiscovery.classificationIsCurrent(this.classification)
    )
      this.hints = hints
  }

  get candidate(): boolean {
    return Boolean(this.hints && this.previous)
  }

  retain(): boolean {
    const prior = this.previous
    this.previous = false
    if (
      !prior ||
      !this.hints ||
      !passwordFieldDiscovery.classificationIsCurrent(this.classification)
    )
      return false
    const previousNodes = prior.dependencies.values()
    const live = loginSurface()
    if (
      !live ||
      live.host !== prior.host ||
      live.form !== prior.form ||
      live.focused !== prior.focused ||
      live.route !== prior.route ||
      live.surface !== prior.surface ||
      !live.preparation ||
      live.preparation !== prior.preparation ||
      live.dependencies.length !== prior.dependencies.length ||
      !live.dependencies.every((node) => node === previousNodes.next().value) ||
      !passwordFormInteraction.matchesPreparedWorkflowInputs(this.hints)
    )
      return false
    this.mounted = live
    return true
  }

  snapshotDelivered(): void {
    this.delivered = true
  }

  rememberMount(): void {
    this.previous = false
    if (
      !this.delivered ||
      !this.hints ||
      !passwordFieldDiscovery.classificationIsCurrent(this.classification) ||
      !this.preparation ||
      this.preparation !== passwordFormInteraction.completedWorkflowPreparation
    )
      return
    this.mounted = loginSurface()
  }
}
