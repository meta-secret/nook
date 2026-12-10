import { describe, expect, test } from 'bun:test'
import { isBitwardenImportPopup } from '../src/background/service-worker/bitwarden-import-sender'
import { readBitwardenImportResponse } from '../src/lib/bitwarden-cloud-import'

const id = 'a'.repeat(32)
const url = (page: string): string => `chrome-extension://${id}/${page}`
const popup = url('popup/index.html?intent=bitwarden-import')
const tab: chrome.tabs.Tab = {
  id: 1,
  index: 0,
  pinned: false,
  highlighted: true,
  windowId: 1,
  active: true,
  incognito: false,
  selected: true,
  discarded: false,
  autoDiscardable: true,
  frozen: false,
  lastAccessed: 0,
  groupId: -1,
}

describe('user-initiated extension vault migration', () => {
  test('only the top-level import popup of this installation may submit', () => {
    const sender: chrome.runtime.MessageSender = {
      id,
      url: popup,
      tab,
      frameId: 0,
    }
    expect(
      isBitwardenImportPopup({
        sender,
        runtimeId: id,
        popupUrl: url('popup/index.html'),
      }),
    ).toBe(true)
    const rejected: chrome.runtime.MessageSender[] = [
      {
        ...sender,
        url: 'https://nokey.sh/popup/index.html?intent=bitwarden-import',
      },
      { ...sender, url: 'https://example.org' },
      { ...sender, url: popup.replace(id, 'b'.repeat(32)) },
      { ...sender, url: popup.replace('bitwarden-import', 'unlock') },
      { ...sender, url: popup.replace('popup/', 'content/') },
      { ...sender, frameId: 1 },
      { ...sender, id: 'other-extension' },
    ]
    for (const candidate of rejected) {
      expect(
        isBitwardenImportPopup({
          sender: candidate,
          runtimeId: id,
          popupUrl: url('popup/index.html'),
        }),
      ).toBe(false)
    }
  })
  test('only import counts cross back to the popup', () => {
    const counts = {
      kind: 'Imported',
      imported: 1,
      skippedDuplicates: 0,
      skippedUnsupported: 0,
      skippedDeleted: 0,
      skippedOrganization: 0,
    }
    expect(
      readBitwardenImportResponse({
        ...counts,
        additionalField: 'private data',
      }),
    ).toEqual(counts)
    expect(readBitwardenImportResponse({ ...counts, imported: -1 })).toEqual({
      kind: 'Rejected',
    })
    expect(
      readBitwardenImportResponse({ ok: false, error: 'private data' }),
    ).toEqual({ kind: 'Rejected' })
  })
})
