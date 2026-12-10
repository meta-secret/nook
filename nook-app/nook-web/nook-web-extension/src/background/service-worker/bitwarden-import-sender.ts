type ImportPopupSender = {
  sender: chrome.runtime.MessageSender
  runtimeId: string
  popupUrl: string
}

enum ImportIntent {
  Bitwarden = 'bitwarden-import',
  ProtonPass = 'proton-pass-import',
}

type ImportPopupCheck = ImportPopupSender & { intent: ImportIntent }

/** Chrome supplies the installation, top frame and document URL for this check. */
function isImportPopup({
  sender,
  runtimeId,
  popupUrl,
  intent,
}: ImportPopupCheck): boolean {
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
  const check: ImportPopupCheck = { ...origin, intent: ImportIntent.Bitwarden }
  return isImportPopup(check)
}

export function isProtonPassImportPopup(origin: ImportPopupSender): boolean {
  const check: ImportPopupCheck = { ...origin, intent: ImportIntent.ProtonPass }
  return isImportPopup(check)
}
