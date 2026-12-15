/** Keep the original separators only for a selection covering all the words. */
export function copySelectedPhrase(
  phrase: string,
): (event: ClipboardEvent) => void {
  return (event: ClipboardEvent): void => {
    const list = event.currentTarget;
    if (
      !(list instanceof HTMLOListElement) ||
      !event.clipboardData ||
      event.defaultPrevented
    )
      return;

    const selection = list.ownerDocument.getSelection();
    if (!selection || selection.rangeCount !== 1 || selection.isCollapsed)
      return;
    const range = selection.getRangeAt(0);
    if (
      !list.contains(range.commonAncestorContainer) ||
      range.toString() !== list.textContent
    )
      return;

    event.clipboardData.setData("text/plain", phrase);
    event.preventDefault();
  };
}
