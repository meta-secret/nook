type ImportPopupSender = {
  sender: chrome.runtime.MessageSender
  runtimeId: string
  popupUrl: string
}

enum ImportIntent {
  Bitwarden = 'bitwarden-import',
  ProtonPass = 'proton-pass-import',
}

/** Chrome supplies the installation, top frame and document URL for this check. */
function isImportPopup(
  { sender, runtimeId, popupUrl }: ImportPopupSender,
  intent: ImportIntent,
): boolean {
  if (
    sender.id !== runtimeId ||
    sender.frameId !== 0 ||
    !sender.tab ||
    !sender.url ||
    !URL.canParse(sender.url)
  )
    return false
  const page = new URL(sender.url)
  const popup = new URL(popupUrl)
  return (
    page.protocol === popup.protocol &&
    page.host === popup.host &&
    page.pathname === popup.pathname &&
    page.searchParams.getAll('intent').length === 1 &&
    page.searchParams.get('intent') === intent
  )
}

export function isBitwardenImportPopup(origin: ImportPopupSender): boolean {
  return isImportPopup(origin, ImportIntent.Bitwarden)
}

export function isProtonPassImportPopup(origin: ImportPopupSender): boolean {
  return isImportPopup(origin, ImportIntent.ProtonPass)
}
