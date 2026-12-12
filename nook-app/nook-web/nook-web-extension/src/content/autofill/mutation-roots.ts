type MutationElements = ReadonlySet<Element>

/** One delivery exposes the current subtrees, even for detached nodes.
 * Only collapse descendant searches. The records still own previous parents,
 * old values and individual targets. No ancestry survives this call. */
export function outermostElements(nodes: MutationElements): MutationElements {
  if (nodes.size < 2) return nodes
  let hasBranch = false
  for (const node of nodes) {
    if (node.childElementCount) {
      hasBranch = true
      break
    }
  }
  if (!hasBranch) return nodes

  const roots = new Set<Element>()
  const ancestry = new Map<Element, boolean>()
  const path: Element[] = []
  for (const node of nodes) {
    let covered = false
    path.length = 0
    for (
      let parent = node.parentElement;
      parent;
      parent = parent.parentElement
    ) {
      if (nodes.has(parent)) {
        covered = true
        break
      }
      if (ancestry.has(parent)) {
        covered = ancestry.get(parent) === true
        break
      }
      path.push(parent)
    }
    for (const ancestor of path) ancestry.set(ancestor, covered)
    if (!covered) roots.add(node)
  }
  return roots
}
