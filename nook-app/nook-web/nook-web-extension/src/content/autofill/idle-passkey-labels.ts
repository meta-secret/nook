import { type AuthenticationMutationBatch } from '../../../../nook-web-shared/src/extension/authentication-fact-attributes'
import { passkeyControlSelector } from '../../../../nook-web-shared/src/extension/password-form-fields'

const labelled = '[aria-labelledby]'

type LabelReference = {
  readonly tokens: string
  readonly element: WeakRef<Element>
}

/** Native ID references let labels change outside their control's subtree. */
export class IdlePasskeyLabels {
  private initialized = false
  private readonly byId = new Map<string, Set<LabelReference>>()
  private readonly byElement = new WeakMap<Element, LabelReference>()

  private update(element: Element): void {
    const previous = this.byElement.get(element)
    const tokens =
      element.getRootNode() === document
        ? element.getAttribute('aria-labelledby') || ''
        : ''
    if ((previous?.tokens || '') === tokens) return
    if (previous) {
      for (const id of previous.tokens.split(/\s+/u)) {
        const references = this.byId.get(id)
        if (references?.delete(previous) && !references.size)
          this.byId.delete(id)
      }
      this.byElement.delete(element)
    }
    if (!tokens) return
    const reference: LabelReference = { tokens, element: new WeakRef(element) }
    this.byElement.set(element, reference)
    for (const id of tokens.split(/\s+/u).filter(Boolean)) {
      const references = this.byId.get(id)
      if (references) references.add(reference)
      else this.byId.set(id, new Set([reference]))
    }
  }

  /** Records describe intermediate edits, but their nodes expose the final DOM. */
  synchronize(records: AuthenticationMutationBatch): void {
    if (!this.initialized) return
    const roots = new Set<Element>()
    for (const record of records) {
      if (
        record.attributeName === 'aria-labelledby' &&
        record.target instanceof Element
      ) {
        this.update(record.target)
      } else if (record.type === 'childList') {
        for (const node of [...record.addedNodes, ...record.removedNodes])
          if (node instanceof Element) roots.add(node)
      }
    }
    for (const root of roots) {
      if (root.hasAttribute('aria-labelledby') || this.byElement.has(root))
        this.update(root)
      if (root.childElementCount)
        for (const child of root.querySelectorAll(labelled)) this.update(child)
    }
  }

  affected(record: MutationRecord): Set<Element> {
    const controls = new Set<Element>()
    if (this.initialized && !this.byId.size) return controls
    const add = (id: string): void => {
      if (!this.initialized) {
        for (const element of document.querySelectorAll(labelled))
          this.update(element)
        this.initialized = true
      }
      // Read eligibility live so role, href, type and marker changes need no reindex.
      for (const ref of this.byId.get(id) || []) {
        const element = ref.element.deref()
        if (
          element?.getRootNode() === document &&
          element.matches(passkeyControlSelector)
        )
          controls.add(element)
      }
    }
    if (record.attributeName === 'id' && record.oldValue) add(record.oldValue)
    for (
      let element =
        record.target instanceof Element
          ? record.target
          : record.target.parentElement;
      element;
      element = element.parentElement
    ) {
      if (element.id) add(element.id)
    }
    for (const node of [...record.addedNodes, ...record.removedNodes]) {
      if (!(node instanceof Element)) continue
      if (node.id) add(node.id)
      if (node.childElementCount) {
        for (const element of node.querySelectorAll('[id]')) add(element.id)
      }
    }
    return controls
  }
}
