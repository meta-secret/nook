import { Match } from 'effect'
import {
  authenticationFactObserver,
  type AuthenticationMutationBatch,
} from '../../../../nook-web-shared/src/extension/authentication-fact-attributes'
import {
  type PasswordFormObservation,
  passwordFieldDiscovery,
} from '../../../../nook-web-shared/src/extension/password-forms'
import { pageQrCapture } from '../../lib/page-qr-capture'

export const AUTHENTICATION_MUTATION_ATTRIBUTE_FILTER = [
  'aria-describedby',
  'aria-disabled',
  'aria-hidden',
  'aria-label',
  'aria-labelledby',
  'aria-modal',
  'alt',
  'action',
  'autocomplete',
  'class',
  'data-qa',
  'data-auto-submit',
  'data-autosubmit',
  'data-nook-manual-checkpoint',
  'data-nook-passkey-control',
  'data-submit-on-input',
  'data-testid',
  'disabled',
  'form',
  'formaction',
  'formmethod',
  'for',
  'hidden',
  'href',
  'id',
  'inert',
  'inputmode',
  'maxlength',
  'name',
  'method',
  'open',
  'onchange',
  'oninput',
  'pattern',
  'placeholder',
  'readonly',
  'role',
  'src',
  'style',
  'tabindex',
  'title',
  'type',
  'value',
] as const

export const AUTHENTICATION_VIEWPORT_EVENTS = ['resize', 'scroll'] as const

export type MountedWidgetMutationRequest = {
  record: MutationRecord
  mountedHost: HTMLElement | false
}

export type AuthenticationWorkflowMutationRequest = {
  record: MutationRecord
  workflow: PasswordFormObservation
}

export type AuthenticationMutationImpactRequest = {
  records: AuthenticationMutationBatch
  mountedHost: HTMLElement | false
  renderedWorkflow: PasswordFormObservation | false
}

export type AuthenticationMutationImpact = {
  shouldRemountRenderedWorkflow: boolean
  shouldScheduleScan: boolean
}

type OwnedFormAssociationRequest = {
  node: Node
  boundary: HTMLFormElement
}

const AUTHENTICATION_WORKFLOW_MUTATION_SELECTOR = [
  'a[href]',
  'canvas',
  'form',
  'img',
  'iframe',
  'input',
  'button',
  'label',
  'legend',
  'select',
  'textarea',
  'svg',
  '[role="button"]',
  '[data-nook-manual-checkpoint]',
  '[data-nook-passkey-control]',
].join(',')

const AUTHENTICATION_RECOVERY_MUTATION_SELECTOR =
  'h1, h2, h3, h4, h5, h6, [role="heading"], label, legend'

type WorkflowLabelDependencyRequest = {
  record: MutationRecord
  boundary: ParentNode
}

type PreviousIdentityDependencyRequest = {
  record: MutationRecord
  referencedIds: ReadonlySet<string>
  controlIds: ReadonlySet<string>
}

/** Owns the browser runtime resources shared by these interactions. */
class AuthenticationSurfaceObservation {
  hasCredentialSurface(root: Document): boolean {
    const query: Parameters<
      typeof passwordFieldDiscovery.findPasswordFields
    >[0] = { root }
    return (
      passwordFieldDiscovery.findPasswordFields(query).length > 0 ||
      passwordFieldDiscovery.findUsernameFields(query).length > 0 ||
      passwordFieldDiscovery.findOneTimeCodeFields(query).length > 0 ||
      passwordFieldDiscovery.pageHasPasskeyControl(root)
    )
  }

  private mutationTouchesAuthenticationRecoveryCopy(
    record: MutationRecord,
  ): boolean {
    const containsRecoveryCopyElement = (node: Node): boolean =>
      node instanceof Element &&
      (node.matches(AUTHENTICATION_RECOVERY_MUTATION_SELECTOR) ||
        Boolean(node.querySelector(AUTHENTICATION_RECOVERY_MUTATION_SELECTOR)))
    if (record.type === 'childList') {
      const target =
        record.target instanceof Element
          ? record.target
          : record.target.parentElement
      if (target?.closest(AUTHENTICATION_RECOVERY_MUTATION_SELECTOR))
        return true
      return [...record.addedNodes, ...record.removedNodes].some(
        containsRecoveryCopyElement,
      )
    }
    if (record.type === 'attributes') {
      return containsRecoveryCopyElement(record.target)
    }
    return Boolean(
      record.target.parentElement?.closest(
        AUTHENTICATION_RECOVERY_MUTATION_SELECTOR,
      ),
    )
  }

  private mutationsCanIntroduceManualCheckpoint(
    records: AuthenticationMutationBatch,
  ): boolean {
    const scopes = new Set<Element>()
    const addScope = (node: Node): void => {
      switch (true) {
        case node instanceof Element:
          scopes.add(node)
          break
        case node.parentElement instanceof Element:
          scopes.add(node.parentElement)
          break
        case true:
        default:
          break
      }
    }
    for (const record of records) {
      switch (record.type) {
        case 'childList':
          record.addedNodes.forEach(addScope)
          record.removedNodes.forEach(addScope)
          break
        case 'attributes':
        case 'characterData':
          addScope(record.target)
          break
      }
    }
    const documents = new Set(
      Array.from(scopes, (scope) => scope.ownerDocument),
    )
    return (
      [...documents].some((document) =>
        passwordFieldDiscovery.documentHasExplicitManualCheckpoint(document),
      ) ||
      [...scopes].some((scope) =>
        passwordFieldDiscovery.scopeHasManualCheckpoint(scope),
      )
    )
  }

  mutationBelongsOnlyToMountedWidget(
    request: MountedWidgetMutationRequest,
  ): boolean {
    const { record, mountedHost } = request
    if (!mountedHost && record.type === 'childList') {
      const changedNodes = [...record.addedNodes, ...record.removedNodes]
      return (
        changedNodes.length > 0 &&
        changedNodes.every(
          (node) =>
            node instanceof HTMLElement && node.id === 'nook-auth-widget',
        )
      )
    }
    if (!mountedHost) return false
    if (record.target === mountedHost || mountedHost.contains(record.target)) {
      return true
    }
    if (record.type !== 'childList') return false
    const changedNodes = [...record.addedNodes, ...record.removedNodes]
    return (
      changedNodes.length > 0 &&
      changedNodes.every((node) => node === mountedHost)
    )
  }

  authenticationWorkflowBoundary(
    workflow: PasswordFormObservation,
  ): ParentNode {
    if (
      workflow.formScope.kind === 'owned' &&
      workflow.root === workflow.formScope.owner.ownerDocument
    ) {
      return workflow.formScope.owner
    }
    return workflow.root
  }

  private nodeTouchesOwnedFormAssociation({
    node,
    boundary,
  }: OwnedFormAssociationRequest): boolean {
    const controls = Array.from(boundary.elements)
    let element: Element
    if (node instanceof Element) element = node
    else if (node.parentElement instanceof Element) element = node.parentElement
    else return false
    if (
      controls.some(
        (control) =>
          control === element ||
          control.contains(element) ||
          element.contains(control),
      )
    ) {
      return true
    }
    const associatedLabel = element.closest('label')
    if (
      associatedLabel?.control &&
      controls.includes(associatedLabel.control)
    ) {
      return true
    }
    return Array.from(element.querySelectorAll('label')).some((label) => {
      const control = label.control
      return control ? controls.includes(control) : false
    })
  }

  private mutationTouchesWorkflowLabelDependency(
    request: WorkflowLabelDependencyRequest,
  ): boolean {
    const { record, boundary } = request
    const referencedIds = new Set<string>()
    for (const control of boundary.querySelectorAll<HTMLElement>(
      '[aria-labelledby]',
    )) {
      const labelledBy = control.getAttribute('aria-labelledby')
      if (!labelledBy) continue
      for (const id of labelledBy.split(/\s+/u)) {
        if (id) referencedIds.add(id)
      }
    }
    const controlIds = new Set<string>()
    const nativeLabels = new Set<HTMLLabelElement>()
    for (const control of boundary.querySelectorAll<
      | HTMLButtonElement
      | HTMLInputElement
      | HTMLSelectElement
      | HTMLTextAreaElement
    >('button, input, select, textarea')) {
      if (control.id) controlIds.add(control.id)
      if (control.labels) {
        for (const label of control.labels) nativeLabels.add(label)
      }
    }
    const changedNodes =
      record.type === 'childList'
        ? [...record.addedNodes, ...record.removedNodes]
        : [record.target]
    if (record.type === 'childList' && record.target instanceof Element) {
      const target = record.target
      if (
        [...nativeLabels].some(
          (label) => label === target || label.contains(target),
        ) ||
        (target.id && referencedIds.has(target.id)) ||
        (target instanceof HTMLLabelElement && controlIds.has(target.htmlFor))
      ) {
        return true
      }
    }
    const previousIdentityRequest: PreviousIdentityDependencyRequest = {
      record,
      referencedIds,
      controlIds,
    }
    return (
      changedNodes.some((node) => {
        const element =
          node instanceof Element
            ? node
            : node.parentElement instanceof Element
              ? node.parentElement
              : false
        if (!element) return false
        if (
          [...nativeLabels].some(
            (label) => label.contains(element) || element.contains(label),
          )
        ) {
          return true
        }
        const identifiedElements = [
          element,
          ...element.querySelectorAll<HTMLElement>('[id]'),
        ]
        if (
          identifiedElements.some(
            (candidate) => candidate.id && referencedIds.has(candidate.id),
          )
        ) {
          return true
        }
        const labels = [
          ...(element instanceof HTMLLabelElement ? [element] : []),
          ...element.querySelectorAll<HTMLLabelElement>('label'),
        ]
        return labels.some((label) => controlIds.has(label.htmlFor))
      }) ||
      this.mutationPreviousIdentityTouchesWorkflow(previousIdentityRequest)
    )
  }

  private mutationPreviousIdentityTouchesWorkflow({
    record,
    referencedIds,
    controlIds,
  }: PreviousIdentityDependencyRequest): boolean {
    if (record.type !== 'attributes' || !record.oldValue) return false
    if (record.attributeName === 'id') return referencedIds.has(record.oldValue)
    return record.attributeName === 'for' && controlIds.has(record.oldValue)
  }

  mutationTouchesAuthenticationWorkflow(
    request: AuthenticationWorkflowMutationRequest,
  ): boolean {
    const { record, workflow } = request
    const boundary = this.authenticationWorkflowBoundary(workflow)
    if (!(boundary instanceof Node)) return true
    if (boundary === record.target || boundary.contains(record.target)) {
      return true
    }
    if (
      record.type === 'attributes' &&
      record.target instanceof Element &&
      record.target.contains(boundary)
    ) {
      return true
    }
    const labelDependencyRequest: WorkflowLabelDependencyRequest = {
      record,
      boundary,
    }
    if (this.mutationTouchesWorkflowLabelDependency(labelDependencyRequest)) {
      return true
    }
    // An ancestor of the form contains every owned control, so a change to its
    // children reaches the workflow only through the nodes compared below.
    if (
      boundary instanceof HTMLFormElement &&
      !record.target.contains(boundary)
    ) {
      const associationRequest: OwnedFormAssociationRequest = {
        node: record.target,
        boundary,
      }
      if (this.nodeTouchesOwnedFormAssociation(associationRequest)) return true
    }
    if (record.type !== 'childList') return false
    return [...record.addedNodes, ...record.removedNodes].some((node) => {
      if (boundary.contains(node) || node.contains(boundary)) return true
      if (boundary instanceof HTMLFormElement) {
        const associationRequest: OwnedFormAssociationRequest = {
          node,
          boundary,
        }
        return this.nodeTouchesOwnedFormAssociation(associationRequest)
      }
      return false
    })
  }

  private mutationTouchesAuthenticationControl(
    record: MutationRecord,
  ): boolean {
    const containsAuthenticationControl = (node: Node): boolean =>
      node instanceof Element &&
      (node.matches(AUTHENTICATION_WORKFLOW_MUTATION_SELECTOR) ||
        Boolean(node.querySelector(AUTHENTICATION_WORKFLOW_MUTATION_SELECTOR)))
    if (record.type === 'childList') {
      // Replacing textContent delivers childList records with text nodes.
      // The containing control can become a login or passkey affordance.
      if (
        record.target instanceof Element &&
        record.target.closest(AUTHENTICATION_WORKFLOW_MUTATION_SELECTOR)
      )
        return true
      return [...record.addedNodes, ...record.removedNodes].some(
        containsAuthenticationControl,
      )
    }
    if (record.type === 'attributes') {
      return containsAuthenticationControl(record.target)
    }
    return Boolean(
      record.target.parentElement?.closest(
        AUTHENTICATION_WORKFLOW_MUTATION_SELECTOR,
      ),
    )
  }

  authenticationMutationImpact({
    records,
    mountedHost,
    renderedWorkflow,
  }: AuthenticationMutationImpactRequest): AuthenticationMutationImpact {
    const pageMutations = records.filter((record) => {
      switch (this.mutationRetainsAttributeValue(record)) {
        case true:
          return false
        case false:
          break
      }
      const mountedWidgetRequest: MountedWidgetMutationRequest = {
        record,
        mountedHost,
      }
      return !this.mutationBelongsOnlyToMountedWidget(mountedWidgetRequest)
    })
    const shouldRemountRenderedWorkflow =
      renderedWorkflow !== false &&
      pageMutations.some((record) => {
        const workflowRequest: AuthenticationWorkflowMutationRequest = {
          record,
          workflow: renderedWorkflow,
        }
        return this.mutationTouchesAuthenticationWorkflow(workflowRequest)
      })
    const shouldScheduleScan =
      shouldRemountRenderedWorkflow ||
      pageMutations.some(
        (record) =>
          this.mutationTouchesAuthenticationControl(record) ||
          this.mutationTouchesAuthenticationRecoveryCopy(record),
      ) ||
      authenticationFactObserver.authenticationFactMutationsTouchLabelDependency(
        pageMutations,
      ) ||
      pageQrCapture.authenticationAuthenticatorSetupMutationsRequireScan(
        pageMutations,
      ) ||
      this.mutationsCanIntroduceManualCheckpoint(pageMutations)
    return {
      shouldRemountRenderedWorkflow,
      shouldScheduleScan,
    }
  }

  private mutationRetainsAttributeValue(record: MutationRecord): boolean {
    switch (record.type) {
      case 'attributes':
        return Match.value(record.target).pipe(
          Match.when(Match.instanceOf(Element), (element) =>
            Match.value(record.attributeName).pipe(
              Match.when(
                Match.string,
                (attribute) =>
                  element.getAttribute(attribute) === record.oldValue,
              ),
              Match.orElse(() => false),
            ),
          ),
          Match.orElse(() => false),
        )
      case 'childList':
        return false
      case 'characterData':
        return false
    }
  }
}

export const authenticationSurfaceObservation =
  new AuthenticationSurfaceObservation()

/** An in-flight widget requires current Rust checkpoint evidence before it can mount. */
export class AuthenticationCheckpointObservation {
  revision = 0
  present = false

  constructor(private readonly wake: () => void) {}

  observePage(): void {
    this.present = passwordFieldDiscovery.pageHasManualCheckpoint(document)
  }

  async canPublishAfterMutations(revision: number): Promise<boolean> {
    if (revision !== this.revision) {
      // The visible page copy may be new to Rust since this scan began.
      const classification = passwordFieldDiscovery.nextClassification
      await passwordFieldDiscovery.prepareCompanionClassification(document)
      if (!passwordFieldDiscovery.classificationIsCurrent(classification))
        return false
    }
    return !this.changed()
  }

  changed(): boolean {
    const checkpoint = passwordFieldDiscovery.pageHasManualCheckpoint(document)
    if (checkpoint === this.present) return false
    this.present = checkpoint
    this.wake()
    return true
  }
}
