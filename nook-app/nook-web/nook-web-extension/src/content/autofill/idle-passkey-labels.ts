import { type AuthenticationMutationBatch } from '../../../../nook-web-shared/src/extension/authentication-fact-attributes'
import { passkeyControlSelector } from '../../../../nook-web-shared/src/extension/password-form-fields'
import { outermostElements } from './mutation-roots'

const labelled = '[aria-labelledby]'

type LabelReference = {
  readonly tokens: string
  readonly element: WeakRef<Element>
}
type ChangedRoots = ReadonlySet<Element>
type ChangedIds = ReadonlySet<string>
type LabelReferences = ReadonlySet<LabelReference>
interface LabelChanges {
  readonly inserted: Set<Element>
  readonly controls: Set<Element>
}

/** Mutation records contain live nodes. Within this delivery, shared parents
 * have the same final ancestry and each touched ID needs one reverse lookup. */
class ChangedLabelIds {
  readonly ids = new Set<string>()
  private readonly inspected = new Set<Element>()

  constructor(records: AuthenticationMutationBatch) {
    for (const record of records) this.record(record)
  }

  private record(record: MutationRecord): void {
    switch (record.type) {
      case 'attributes': {
        // Retain old endpoints even if the node was subsequently detached.
        // Changing an ID alone cannot change its ancestors' label text.
        if (
          record.attributeName !== 'id' ||
          !(record.target instanceof Element)
        )
          return
        const current = record.target.id
        if (current === record.oldValue) return
        if (record.oldValue) this.ids.add(record.oldValue)
        if (current) this.ids.add(current)
        return
      }
      case 'characterData':
      case 'childList':
        this.ancestors(record.target)
    }
  }

  private ancestors(target: Node): void {
    let node = target instanceof Element ? target : target.parentElement
    while (node && !this.inspected.has(node)) {
      this.inspected.add(node)
      const id = node.id
      if (id) this.ids.add(id)
      node = node.parentElement
    }
  }

  include(roots: ChangedRoots): void {
    for (const root of roots) {
      if (!this.inspected.has(root)) {
        const id = root.id
        if (id) this.ids.add(id)
      }
      if (!root.childElementCount) continue
      for (const element of root.querySelectorAll('[id]')) {
        if (!this.inspected.has(element)) this.ids.add(element.id)
      }
    }
    this.ids.delete('')
  }
}

/** Native ID references let labels change outside their control's subtree. */
export class IdlePasskeyLabels {
  private static readonly EMPTY: LabelReferences = new Set<LabelReference>()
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
  synchronize(records: AuthenticationMutationBatch): LabelChanges {
    const changed = new Set<Element>()
    for (const record of records) {
      switch (record.type) {
        case 'attributes':
          this.retarget(record)
          break
        case 'characterData':
          break
        case 'childList':
          for (const node of record.addedNodes)
            if (node instanceof Element) changed.add(node)
          for (const node of record.removedNodes)
            if (node instanceof Element) changed.add(node)
      }
    }
    const roots = outermostElements(changed)
    const inserted = this.synchronizeRoots(roots)
    // Synchronize references before selecting affected IDs. A reference may
    // have appeared or moved after its label changed in this same delivery.
    if (this.initialized && !this.byId.size)
      return { inserted, controls: new Set() }
    const changes = new ChangedLabelIds(records)
    if (changes.ids.size && !this.initialized) {
      this.initializeReferences()
      if (!this.byId.size) return { inserted, controls: new Set() }
    }
    changes.include(roots)
    return { inserted, controls: this.affectedControls(changes.ids) }
  }

  private initializeReferences(): void {
    for (const element of document.querySelectorAll(labelled))
      this.update(element)
    this.initialized = true
  }

  private affectedControls(ids: ChangedIds): Set<Element> {
    const controls = new Set<Element>()
    if (!ids.size) return controls
    if (!this.initialized) this.initializeReferences()
    if (!this.byId.size) return controls
    // Read eligibility live so role, href, type and marker changes need no reindex.
    for (const id of ids) {
      for (const ref of this.referencedControls(id)) {
        const element = ref.element.deref()
        if (
          element?.getRootNode() === document &&
          element.matches(passkeyControlSelector)
        )
          controls.add(element)
      }
    }
    return controls
  }

  private referencedControls(id: string): LabelReferences {
    return this.byId.get(id) || IdlePasskeyLabels.EMPTY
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

  private synchronizeRoots(roots: ChangedRoots): Set<Element> {
    const inserted = new Set<Element>()
    for (const node of roots) {
      switch (node.getRootNode() === document) {
        case false:
          this.forgetDetached(node)
          continue
        case true:
          break
      }
      this.track(node)
      inserted.add(node)
      switch (node.childElementCount) {
        case 0:
          continue
        default:
          break
      }
      for (const child of node.querySelectorAll(this.selector)) {
        this.track(child)
        inserted.add(child)
      }
    }
    return inserted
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
  private forgetDetached(root: Element): void {
    switch (this.byId.size) {
      case 0:
        return
      default:
        break
    }
    if (root.hasAttribute('aria-labelledby') || this.byElement.has(root))
      this.update(root)
    if (root.childElementCount)
      for (const child of root.querySelectorAll(labelled)) this.update(child)
  }
}
