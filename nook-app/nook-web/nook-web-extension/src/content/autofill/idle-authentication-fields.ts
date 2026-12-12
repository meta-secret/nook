import { outermostElements } from './mutation-roots'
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

function containsField(node: Element): boolean {
  return (
    (node.localName === 'input' && node.matches(editControl)) ||
    (node.childElementCount > 0 && Boolean(node.querySelector(editControl)))
  )
}

function* controlsAt(node: Element): Iterable<Element> {
  if (node.matches(formControl)) yield node
  if (node.childElementCount) yield* node.querySelectorAll(formControl)
}

enum FieldChange {
  Text,
  Owner,
  Control,
}

type FieldDependency = {
  readonly target: Element
  readonly change: FieldChange
  readonly checkedForms: Set<HTMLFormElement>
}

type ControlTree = {
  readonly node: Element
  readonly changes: Map<Element, FieldChange>
}

type RemovedControl = ControlTree & {
  readonly previousParents: ReadonlyMap<Element, Set<Element>>
  readonly additions: ReadonlySet<Element>
}

type Association = {
  readonly node: Element
  readonly control: Element | false
}

function associatedRoot({ node, control }: Association): Element | false {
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
    const added = new Set<Element>()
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
        if (node instanceof Element && node.isConnected) added.add(node)
      }
    }
    for (const node of outermostElements(added)) {
      if (containsField(node)) {
        this.armed = true
        return true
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

  private fieldDependsOn({
    target,
    change,
    checkedForms,
  }: FieldDependency): boolean {
    const control =
      change === FieldChange.Control
        ? target
        : target.closest(formControl) || false
    if (change === FieldChange.Text && !control) return false
    const scopes = this.fieldScopes()
    if (scopes.ancestors.has(target)) return true
    const association: Association = { node: target, control }
    const root = associatedRoot(association)
    if (root && (scopes.ancestors.has(root) || scopes.forms.has(root)))
      return true
    if (root instanceof HTMLFormElement && !checkedForms.has(root)) {
      checkedForms.add(root)
      for (const item of root.elements) {
        if (editableField(item)) return true
      }
    }
    if (!control) return false
    for (
      let parent = target.parentElement;
      parent;
      parent = parent.parentElement
    ) {
      if (scopes.unownedParents.has(parent)) return true
    }
    return false
  }

  private changedControl({ node, changes }: ControlTree): boolean {
    // The control selector includes every input. Search each subtree once.
    for (const control of controlsAt(node)) {
      if (control.localName === 'input' && control.matches(editControl))
        return true
      changes.set(control, FieldChange.Control)
    }
    return false
  }

  private removedControl({
    node,
    previousParents,
    additions,
    changes,
  }: RemovedControl): boolean {
    // A control may have moved through several parents before ending up
    // under a different removed root. Preserve every prior relationship.
    const visited = new Set<Element>()
    const moved = additions.has(node)
    for (const control of controlsAt(node)) {
      if (control.localName === 'input' && control.matches(editControl))
        return true
      if (moved) changes.set(control, FieldChange.Control)
      for (
        let ancestor: Element | false = control;
        ancestor && !visited.has(ancestor);
        ancestor = ancestor.parentElement || false
      ) {
        visited.add(ancestor)
        const parents = previousParents.get(ancestor)
        if (parents) {
          for (const parent of parents) {
            if (
              parent !== this.document.body &&
              parent !== this.document.documentElement
            )
              changes.set(parent, FieldChange.Owner)
          }
        }
        if (ancestor === node) break
      }
    }
    if (!visited.size) return false
    const controls = node.hasAttribute('form') ? [node] : []
    if (node.childElementCount)
      controls.push(...node.querySelectorAll('[form]'))
    for (const item of controls) {
      const id = item.getAttribute('form')
      const owner = id && this.document.getElementById(id)
      if (owner instanceof HTMLFormElement)
        changes.set(owner, FieldChange.Owner)
    }
    return false
  }

  changed(records: AuthenticationMutationBatch): boolean {
    if (!this.touchesFields(records)) return false
    this.refresh()
    return true
  }

  private touchesFields(records: AuthenticationMutationBatch): boolean {
    const changes = new Map<Element, FieldChange>()
    const added = new Set<Element>()
    const previousParents = new Map<Element, Set<Element>>()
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
        changes.set(target, FieldChange.Owner)
        continue
      }
      if (record.type === 'childList') {
        for (const node of record.addedNodes) {
          if (node instanceof Element) added.add(node)
        }
        for (const node of record.removedNodes) {
          if (!(node instanceof Element)) continue
          const parents = previousParents.get(node)
          if (parents) parents.add(target)
          else previousParents.set(node, new Set([target]))
        }
      }
      // Text inside a field's label or advance control can change its workflow.
      if (!changes.has(target)) changes.set(target, FieldChange.Text)
    }
    const additions = outermostElements(added)
    const removals = outermostElements(new Set(previousParents.keys()))
    for (const node of additions) {
      // A moved subtree needs both owner checks but only one control search.
      if (removals.has(node)) continue
      const inserted: ControlTree = { node, changes }
      if (this.changedControl(inserted)) return true
    }
    for (const node of removals) {
      const removed: RemovedControl = {
        node,
        previousParents,
        additions,
        changes,
      }
      if (this.removedControl(removed)) return true
    }
    const checkedForms = new Set<HTMLFormElement>()
    for (const [target, change] of changes) {
      const dependency: FieldDependency = { target, change, checkedForms }
      if (this.fieldDependsOn(dependency)) return true
    }
    return false
  }
}
