import { passkeyControlSelector } from '../../../../nook-web-shared/src/extension/password-form-fields'

const labelledControl = ':is(' + passkeyControlSelector + ')[aria-labelledby]'

/** Native ID references let labels change outside their control's subtree. */
export class IdlePasskeyLabels {
  private byId: Map<string, Set<Element>> | false = false

  invalidate(): void {
    this.byId = false
  }

  structureChanged(node: Element): void {
    if (
      this.byId &&
      (node.matches(labelledControl) ||
        (node.childElementCount && node.querySelector(labelledControl)))
    )
      this.invalidate()
  }

  private references(): Map<string, Set<Element>> {
    if (this.byId) return this.byId
    const references = new Map<string, Set<Element>>()
    for (const control of document.querySelectorAll(labelledControl)) {
      for (const id of (control.getAttribute('aria-labelledby') || '')
        .split(/\s+/u)
        .filter(Boolean)) {
        const controls = references.get(id)
        if (controls) controls.add(control)
        else references.set(id, new Set([control]))
      }
    }
    this.byId = references
    return references
  }

  affected(record: MutationRecord): Set<Element> {
    const references = this.references()
    const controls = new Set<Element>()
    if (!references.size) return controls
    const add = (id: string): void => {
      for (const control of references.get(id) || []) controls.add(control)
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
