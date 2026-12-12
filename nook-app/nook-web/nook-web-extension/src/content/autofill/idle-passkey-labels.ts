import { type AuthenticationMutationBatch } from '../../../../nook-web-shared/src/extension/authentication-fact-attributes'
import { passkeyControlSelector } from '../../../../nook-web-shared/src/extension/password-form-fields'

const labelled = '[aria-labelledby]'

type LabelReference = {
  readonly tokens: string
  readonly element: WeakRef<Element>
}
type InsertedTargets = Set<Element>

/** Native ID references let labels change outside their control's subtree. */
export class IdlePasskeyLabels {
  private readonly trackedSelector: string
  private initialized = false
  private readonly byId = new Map<string, Set<LabelReference>>()
  private readonly byElement = new WeakMap<Element, LabelReference>()

  constructor(private readonly insertedSelector: string) {
    this.trackedSelector = insertedSelector + ',' + labelled
  }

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

  /** Share the discovery walk over incoming subtrees. The first ID change
   * still initializes from the whole document so preexisting references count. */
  synchronize(records: AuthenticationMutationBatch): InsertedTargets {
    const inserted = new Set<Element>()
    for (const record of records) {
      switch (record.type) {
        case 'attributes':
          this.retarget(record)
          break
        case 'characterData':
          break
        case 'childList':
          this.forgetDetached(record.removedNodes)
          for (const element of this.additions(record.addedNodes))
            inserted.add(element)
      }
    }
    return inserted
  }

  private retarget(record: MutationRecord): void {
    switch (true) {
      case this.initialized &&
        record.attributeName === 'aria-labelledby' &&
        record.target instanceof Element:
        this.update(record.target)
        break
      case true:
        break
    }
  }

  private *additions(nodes: NodeList): Iterable<Element> {
    for (const node of nodes) {
      switch (true) {
        case !(node instanceof Element):
        case node.getRootNode() !== document:
          continue
        case true:
          break
      }
      this.track(node)
      yield node
      switch (node.childElementCount) {
        case 0:
          continue
        default:
          break
      }
      for (const child of node.querySelectorAll(this.selector)) {
        this.track(child)
        yield child
      }
    }
  }

  private track(element: Element): void {
    switch (this.initialized && element.hasAttribute('aria-labelledby')) {
      case true:
        this.update(element)
        break
      case false:
        break
    }
  }

  private get selector(): string {
    switch (this.initialized) {
      case true:
        return this.trackedSelector
      case false:
        return this.insertedSelector
    }
  }

  /** Records describe intermediate edits, but their nodes expose the final DOM. */
  private forgetDetached(removed: NodeList): void {
    switch (this.byId.size) {
      case 0:
        return
      default:
        break
    }
    for (const root of removed) {
      switch (true) {
        case !(root instanceof Element):
        case root.getRootNode() === document:
          continue
        case true:
          break
      }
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
      switch (this.initialized && !this.byId.size) {
        case true:
          return controls
        case false:
          break
      }
      if (!(node instanceof Element)) continue
      if (node.id) add(node.id)
      if (node.childElementCount) {
        for (const element of node.querySelectorAll('[id]')) add(element.id)
      }
    }
    return controls
  }
}
