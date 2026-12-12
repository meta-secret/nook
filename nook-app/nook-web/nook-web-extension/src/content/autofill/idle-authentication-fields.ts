import type { AuthenticationMutationBatch } from '../../../../nook-web-shared/src/extension/authentication-fact-attributes'

// Password, identifier and OTP discovery consumes editable inputs. Player
// sliders, transport buttons and other non-editable controls cannot be targets.
const editControl =
  'input:not([type="button" i],[type="submit" i],[type="reset" i],[type="image" i],[type="range" i],[type="color" i],[type="file" i],[type="hidden" i],[type="radio" i],[type="checkbox" i])'
const formControl = 'button,input,label,a[href],[role="button"]'

export function editableField(
  target: Event['target'],
): HTMLInputElement | false {
  if (target instanceof HTMLInputElement && target.matches(editControl))
    return target
  return false
}

/** Discovery observes rendered text, not the identity of a replaced Text node. */
export function idleDiscoveryChanges(
  records: AuthenticationMutationBatch,
): AuthenticationMutationBatch {
  // Mutation records contain live nodes. When text was edited in the same
  // delivery, the removed node may no longer hold its original data.
  if (records.some((record) => record.type === 'characterData')) return records
  return records.filter((record) => {
    if (
      record.type !== 'childList' ||
      record.addedNodes.length !== 1 ||
      record.removedNodes.length !== 1
    )
      return true
    const added = record.addedNodes[0]
    const removed = record.removedNodes[0]
    return !(
      added instanceof Text &&
      removed instanceof Text &&
      added.isEqualNode(removed)
    )
  })
}

function containsField(node: Node): boolean {
  return (
    node instanceof Element &&
    (node.matches(editControl) ||
      (node.childElementCount > 0 && Boolean(node.querySelector(editControl))))
  )
}

type RemovedControl = {
  readonly node: Element
  readonly previousParent: Element
}

function associatedRoot(node: Element): Element | false {
  const control = node.closest(formControl)
  if (
    control instanceof HTMLLabelElement &&
    control.control?.matches(editControl)
  )
    return control.control
  if (
    control instanceof HTMLButtonElement ||
    control instanceof HTMLInputElement
  ) {
    if (control.form) return control.form
  }
  return node.closest('form,[role="form"]') || false
}

/** Tests changed subtrees and field ownership without discovering the whole page again. */
export class IdleAuthenticationFields {
  private scopes:
    | {
        readonly ancestors: WeakSet<Element>
        readonly forms: WeakSet<Element>
        readonly unownedParents: WeakSet<Element>
      }
    | false = false

  constructor(private readonly document: Document) {}

  // Until an editable input appears, no owner or submitter can affect it.
  // Only an insertion or a changed input type can introduce that dependency.
  private armed = true

  get active(): boolean {
    return this.armed
  }

  observe(records: AuthenticationMutationBatch): boolean {
    if (this.armed) return this.changed(records)
    for (const record of records) {
      if (
        record.type === 'attributes' &&
        record.attributeName === 'type' &&
        record.target.isConnected &&
        editableField(record.target)
      ) {
        this.armed = true
        return true
      }
      if (record.type !== 'childList') continue
      for (const node of record.addedNodes) {
        if (node.isConnected && containsField(node)) {
          this.armed = true
          return true
        }
      }
    }
    return false
  }

  reconcile(): void {
    this.armed = Boolean(this.document.querySelector(editControl))
    this.refresh()
  }

  refresh(): void {
    this.scopes = false
  }

  private fieldScopes() {
    if (this.scopes) return this.scopes
    const ancestors = new WeakSet<Element>()
    const forms = new WeakSet<Element>()
    const unownedParents = new WeakSet<Element>()
    for (const field of this.document.getElementsByTagName('input')) {
      if (!editableField(field)) continue
      if (field.form) forms.add(field.form)
      else if (
        field.parentElement &&
        field.parentElement !== this.document.body &&
        field.parentElement !== this.document.documentElement
      )
        unownedParents.add(field.parentElement)
      for (
        let node: Element | false = field;
        node && !ancestors.has(node);
        node = node.parentElement || false
      )
        ancestors.add(node)
    }
    this.scopes = { ancestors, forms, unownedParents }
    return this.scopes
  }

  private fieldDependsOn(target: Element): boolean {
    const scopes = this.fieldScopes()
    if (scopes.ancestors.has(target)) return true
    const root = associatedRoot(target)
    if (root instanceof HTMLFormElement) {
      for (const control of root.elements) {
        if (editableField(control)) return true
      }
    }
    if (root && (scopes.ancestors.has(root) || scopes.forms.has(root)))
      return true
    if (!target.closest(formControl)) return false
    for (
      let parent = target.parentElement;
      parent;
      parent = parent.parentElement
    ) {
      if (scopes.unownedParents.has(parent)) return true
    }
    return false
  }

  private removedControl({ node, previousParent }: RemovedControl): boolean {
    const control = node.matches(formControl)
      ? node
      : node.querySelector(formControl)
    if (!control) return false
    if (
      previousParent !== this.document.body &&
      previousParent !== this.document.documentElement &&
      this.fieldDependsOn(previousParent)
    )
      return true
    const external = '[form]'
    const controls = node.hasAttribute('form') ? [node] : []
    if (node.childElementCount)
      controls.push(...node.querySelectorAll(external))
    return controls.some((item) => {
      const id = item.getAttribute('form')
      const owner = id && this.document.getElementById(id)
      return owner instanceof HTMLFormElement && this.fieldDependsOn(owner)
    })
  }

  changed(records: AuthenticationMutationBatch): boolean {
    if (!this.touchesFields(records)) return false
    this.refresh()
    return true
  }

  private touchesFields(records: AuthenticationMutationBatch): boolean {
    for (const record of records) {
      const target =
        record.target instanceof Element
          ? record.target
          : record.target.parentElement
      if (!target) continue
      if (record.type === 'attributes') {
        if (
          typeof record.oldValue === 'string' &&
          record.attributeName &&
          target.getAttribute(record.attributeName) === record.oldValue
        )
          continue
        if (
          target instanceof HTMLInputElement &&
          ['type', 'form'].includes(record.attributeName || '')
        )
          return true
        if (this.fieldDependsOn(target)) return true
        continue
      }
      if (record.type === 'childList') {
        for (const node of record.addedNodes) {
          if (
            containsField(node) ||
            (node instanceof Element && this.changedControl(node))
          )
            return true
        }
        for (const node of record.removedNodes) {
          if (containsField(node)) return true
          if (node instanceof Element) {
            const removed: RemovedControl = { node, previousParent: target }
            if (this.removedControl(removed)) return true
          }
        }
      }
      // Text inside a field's label or advance control can change its workflow.
      if (target.closest(formControl) && this.fieldDependsOn(target))
        return true
    }
    return false
  }

  private changedControl(node: Element): boolean {
    if (node.matches(formControl) && this.fieldDependsOn(node)) return true
    if (!node.childElementCount) return false
    for (const control of node.querySelectorAll(formControl)) {
      if (this.fieldDependsOn(control)) return true
    }
    return false
  }
}
