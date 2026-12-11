type ImportPopupSender = {
  sender: chrome.runtime.MessageSender
  runtimeId: string
  popupUrl: string
}

/** Chrome supplies the installation, top frame and document URL for this check. */
export function isBitwardenImportPopup({
  sender,
  runtimeId,
  popupUrl,
}: ImportPopupSender): boolean {
  if (
    sender.id !== runtimeId ||
    sender.frameId !== 0 ||
    !sender.tab ||
    !sender.url
  )
    return false
  const page = new URL(sender.url)
  const popup = new URL(popupUrl)
  return (
    page.protocol === popup.protocol &&
    page.host === popup.host &&
    page.pathname === popup.pathname &&
    page.searchParams.get('intent') === 'bitwarden-import'
  )
}
