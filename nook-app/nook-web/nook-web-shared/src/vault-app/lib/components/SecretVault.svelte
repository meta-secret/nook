<script lang="ts">
  import { type SecretOperationResult } from '$lib/vault/secret-operation-failure'
  import type { SecretMutationOutcome } from '$lib/vault/secrets'
  import { err, ok } from 'neverthrow'
  import {
    NativeVaultStorageFailure,
  } from '$lib/runtime/storage-failure'
  import {
    VaultOperationStale,
    VaultOperationStaleKind,
  } from '$lib/runtime/vault-operation-stale'
  import { Match } from 'effect'
  import type { SecretPageRefreshSnapshot } from '$lib/vault/action-contexts'
  type PaneFocusEvent = FocusEvent & {
    readonly currentTarget: HTMLElement
  }

  type SecretFieldCopy = {
    readonly text: string
    readonly id: string
    readonly field: string
  }

  type SecretCreationSubmission = {
    readonly id: string
    readonly type: SecretType
    readonly data: string
  }

  type SecretReplacementSubmission = {
    readonly oldId: string
    readonly type: SecretType
    readonly data: string
  }

  type SecretAddModeChange = {
    readonly open: boolean
    readonly selection: SecretTypeSelection
  }

  type SecretListItemComparison = readonly [
    left: NookSecretListItem,
    right: NookSecretListItem,
  ]

  type SecretGroup = {
    readonly site: string
    readonly items: NookSecretListItem[]
  }

  type VaultListEntry = {
    readonly item: NookSecretListItem
    readonly row: number
    readonly first: boolean
  }

  type VaultListGroup = {
    readonly site: string
    readonly heading: boolean
    readonly headRow: number
    readonly entries: readonly VaultListEntry[]
  }

  type VaultListLayout = {
    readonly groups: readonly VaultListGroup[]
    readonly rows: number
  }

  type SecretGroupComparison = readonly [left: SecretGroup, right: SecretGroup]

  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import {
    NookSecretTypeFilter,
    SecretCategory,
    VaultEditDecision,
  } from '$app-wasm'

  import {
    Import,
    SearchX,
    TriangleAlert,
    Vault,
    MousePointerClick,
    Plus,
  } from '@lucide/svelte'
  import { Button } from '$lib/components/ui/button'
  import type { VaultEditRestriction, VaultState } from '$lib/vault.svelte'
  import AddSecretForm from './AddSecretForm.svelte'
  import { MobileShellPresence } from './mobile-shell/mobile-shell-presence.svelte'
  import SecretDetailRow from './SecretDetailRow.svelte'
  import VaultListPagination from './vault/VaultListPagination.svelte'
  import VaultListToolbar from './vault/VaultListToolbar.svelte'
  import { VaultSections } from '$lib/vault/secret-sections'
  import type {
    AuthenticatorCodeView,
    NookSecretListItem,
    PasswordGenerationOptions,
  } from '$lib/nook'
  import { SecretType } from '$lib/nook'
  import {
    type DecryptedSecrets,
    SecretExposure,
  } from '$lib/vault/secret-exposure'
  import { onDestroy, untrack } from 'svelte'
  import type { SecretAddEntry } from './vault/secret-add-entry.svelte'
  import {
    SecretTypeSelectionKind,
    type SecretTypeSelection,
  } from '$lib/components/secret-form-state'
  import {
    AuthenticatorCodePresentationKind,
    ClipboardNoticeKind,
    SecretEditorKind,
    SecretRevealKind,
    SecretPageInteractionKind,
    SecretSelectionKind,
    type SecretSelection,
    type AuthenticatorCodePresentation,
    type ClipboardNotice,
    type SecretEditor,
    type SecretReveal,
  } from './secret-vault-state'
  import { PasskeyDetailSelection } from './passkey-detail-selection.svelte'

  let {
    vault,
    isSaving,
    editRestriction = { decision: VaultEditDecision.Allowed },
    secrets = [] as NookSecretListItem[],
    onAddSecret,
    onReplaceSecret,
    onDeleteSecret,
    onGeneratePassword,
    onAddModeChange,
    onImport,
    onListEmptyChange,
    onDetailChange = () => {},
    addEntry,
  }: {
    vault: VaultState
    isSaving: boolean
    editRestriction?: VaultEditRestriction
    secrets?: NookSecretListItem[]
    onAddSecret: (
      args: SecretCreationSubmission,
    ) => Promise<SecretOperationResult<SecretMutationOutcome.Added>>
    onReplaceSecret: (
      args: SecretReplacementSubmission,
    ) => Promise<SecretOperationResult<SecretMutationOutcome.Replaced>>
    onDeleteSecret: (
      id: string,
    ) => Promise<SecretOperationResult<SecretMutationOutcome.Deleted>>
    onGeneratePassword: (options: PasswordGenerationOptions) => string
    onAddModeChange?: (args: SecretAddModeChange) => void
    onImport: () => void
    /** Whether the open section is empty, for the header to hide its Add. */
    onListEmptyChange: (empty: boolean) => void
    /** Whether one secret's detail fills the list's place, for the phone
     * shell to give it the whole screen. */
    onDetailChange?: (open: boolean) => void
    /** The header's Add, which opens this list's type picker. */
    addEntry: SecretAddEntry
  } = $props()

  const phoneShell = MobileShellPresence.current()
  const phone = $derived(phoneShell && phoneShell.shown)
  const editsBlocked = $derived(
    editRestriction.decision !== VaultEditDecision.Allowed,
  )
  let searchPattern = $derived(vault.secretQuery)
  let pageInteraction = $state(SecretPageInteractionKind.Ready)
  let searchLoadSequence = 0
  type SecretSearchCompletion = {
    readonly sequence: number
    readonly result: Awaited<ReturnType<VaultState['loadSecretPage']>>
  }
  type SecretSupersededPagePattern = {
    readonly kind: Match.SafeRefinement<VaultOperationStaleKind.RequestSuperseded>
  }
  type SecretStalePagePattern = {
    readonly kind: Match.SafeRefinement<
      | VaultOperationStaleKind.ContextReplaced
      | VaultOperationStaleKind.OwnerReleased
    >
  }
  type SecretCommittedPagePattern = {
    readonly query: typeof Match.string
  }
  let decryptedSecrets = $state<DecryptedSecrets>({})
  const initialDecryptedSecrets: DecryptedSecrets = {}
  let secretExposure = new SecretExposure(initialDecryptedSecrets)
  let selection = $state<SecretSelection>({ kind: SecretSelectionKind.None })
  let copiedKey = $state<ClipboardNotice>({ kind: ClipboardNoticeKind.Hidden })
  let addSecretOpen = $state(false)
  let formSelectedType = $state<SecretTypeSelection>({
    kind: SecretTypeSelectionKind.ChoosingType,
  })
  let editingItem = $state<SecretEditor>({ kind: SecretEditorKind.Creating })
  let editLoadSequence = 0
  let authenticatorCodes = $state<Record<string, AuthenticatorCodeView>>({})
  const authenticatorCodeCount = $derived(
    Object.keys(authenticatorCodes).length,
  )
  const passkeySelection = new PasskeyDetailSelection(() => vault)

  class SecretVaultOrdering {
    static byType(...[left, right]: SecretListItemComparison): number {
      return left.type - right.type
    }

    static bySite(...[left, right]: SecretGroupComparison): number {
      return left.site.localeCompare(right.site)
    }
  }

  const filteredItems = $derived(secrets)

  const detailOpen = $derived(
    selection.kind === SecretSelectionKind.Selected &&
      filteredItems.some((item) => isSelected(item.id)),
  )
  const visibleItemCount = $derived(secrets.length)
  const sectionDefinition = $derived(
    VaultSections.definition(vault.secretSection),
  )

  const groups = $derived.by(() => {
    const dict: Record<string, NookSecretListItem[]> = {}
    for (const item of filteredItems) {
      const key = item.groupKey
      if (!dict[key]) {
        dict[key] = []
      }
      dict[key].push(item)
    }
    return Object.entries(dict)
      .map(([site, items]) => ({
        site,
        items: items.sort(SecretVaultOrdering.byType),
      }))
      .sort(SecretVaultOrdering.bySite)
  })

  const listLayout = $derived.by((): VaultListLayout => {
    let row = 1
    const laidOut: VaultListGroup[] = []
    for (const group of groups) {
      const heading = group.items.length > 1
      const headRow = row
      if (heading) row += 1
      const entries = group.items.map((item) => {
        const entry: VaultListEntry = { item, row, first: row === 1 }
        row += 1
        return entry
      })
      const laidOutGroup: VaultListGroup = {
        site: group.site,
        heading,
        headRow,
        entries,
      }
      laidOut.push(laidOutGroup)
    }
    return { groups: laidOut, rows: Math.max(1, row - 1) }
  })

  const filtersNarrowed = $derived(
    vault.secretQuery.trim() !== '' ||
      vault.secretTypeFilter !== sectionDefinition.allFilter,
  )
  /** A page request publishes its query before its total arrives, so while
   * one loads the total still counts the previous query's matches. */
  const totalMatchesQuery = $derived.by(() => {
    switch (pageInteraction) {
      case SecretPageInteractionKind.Loading:
        return false
      case SecretPageInteractionKind.Ready:
      case SecretPageInteractionKind.Debouncing:
      case SecretPageInteractionKind.Failed:
        return true
    }
  })
  /** Nothing in the open section yet: no search or filters, and the empty
   * state leads with adding the first item. Clearing a search that matched
   * nothing does not empty the section while the full list loads. */
  const sectionEmpty = $derived(
    totalMatchesQuery && vault.secretTotal === 0 && !filtersNarrowed,
  )
  $effect(() => {
    onListEmptyChange(sectionEmpty)
  })
  // The page owner may already have released the WASM rows at teardown.
  // Remember what the shell saw instead of looking up the selection again.
  let reportedDetail = false
  $effect(() => {
    reportedDetail = detailOpen
    untrack(() => onDetailChange(reportedDetail))
  })
  $effect(() => {
    if (addEntry.take()) untrack(openAddSecret)
  })

  function isSelected(id: string): boolean {
    return (
      selection.kind === SecretSelectionKind.Selected && selection.id === id
    )
  }

  function notifyAddMode() {
    const onAddModeChangeArgs: Parameters<
      NonNullable<typeof onAddModeChange>
    >[0] = {
      open: addSecretOpen,
      selection: formSelectedType,
    }
    onAddModeChange?.(onAddModeChangeArgs)
  }

  function reloadFirstPage(): void {
    const pageRequest: Parameters<typeof vault.loadSecretPage>[0] = {
      query: searchPattern.trim(),
      requestedOffset: 0,
    }
    loadInteractionPage(pageRequest)
  }

  function selectTypeFilter(filter: NookSecretTypeFilter): void {
    vault.secretTypeFilter = filter
    reloadFirstPage()
  }

  function selectSection(section: SecretCategory): void {
    vault.selectSecretSection(section)
    reloadFirstPage()
  }

  function resetTransientSecretViews() {
    secretExposure.free()
    const clearedSecrets: DecryptedSecrets = {}
    secretExposure = new SecretExposure(clearedSecrets)
    decryptedSecrets = {}
    authenticatorCodes = {}
  }

  // On phones the document scrolls beneath the sticky vault bar. Start the
  // chooser at the top each time it mounts, including on return from fields.
  function showPickerStart() {
    document.documentElement.scrollTop = 0
  }

  /** Opens the add form; the vault's header bar calls it for its Add. */
  function openAddSecret(): void {
    if (editsBlocked) return
    editLoadSequence += 1
    resetTransientSecretViews()
    releaseEditingItem()
    formSelectedType = { kind: SecretTypeSelectionKind.ChoosingType }
    addSecretOpen = true
    notifyAddMode()
  }

  function closeAddSecret() {
    editLoadSequence += 1
    releaseEditingItem()
    addSecretOpen = false
    formSelectedType = { kind: SecretTypeSelectionKind.ChoosingType }
    notifyAddMode()
  }

  function releaseEditingItem() {
    if (editingItem.kind === SecretEditorKind.Editing) editingItem.record.free()
    editingItem = { kind: SecretEditorKind.Creating }
  }

  async function openEditItem(item: NookSecretListItem) {
    if (editsBlocked) return
    const sequence = ++editLoadSequence
    const decrypted = await vault.decryptSecret(item.id)
    if (decrypted.isErr()) {
      if (sequence === editLoadSequence)
        vault.errorMsg = vault.t(decrypted.error.translationKey)
      return
    }
    const record = decrypted.value
    if (sequence !== editLoadSequence) {
      record.free()
      return
    }
    resetTransientSecretViews()
    releaseEditingItem()
    editingItem = { kind: SecretEditorKind.Editing, record }
    formSelectedType = {
      kind: SecretTypeSelectionKind.EditingFields,
      itemType: item.type,
    }
    addSecretOpen = true
    notifyAddMode()
  }

  $effect(() => {
    if (addSecretOpen) {
      void formSelectedType
      notifyAddMode()
    }
  })

  function settleSearchPage({
    sequence,
    result,
  }: SecretSearchCompletion): void {
    switch (sequence) {
      case searchLoadSequence:
        break
      default:
        return
    }
    result.match(settleCommittedSearchPage, (failure) => {
      pageInteraction = SecretPageInteractionKind.Failed
      vault.errorMsg = vault.t(failure.translationKey)
    })
  }

  function settleCommittedSearchPage(
    snapshot: SecretPageRefreshSnapshot | VaultOperationStale,
  ): void {
    const supersededPattern: SecretSupersededPagePattern = {
      kind: Match.is(VaultOperationStaleKind.RequestSuperseded),
    }
    const stalePattern: SecretStalePagePattern = {
      kind: Match.is(
        VaultOperationStaleKind.ContextReplaced,
        VaultOperationStaleKind.OwnerReleased,
      ),
    }
    const committedPattern: SecretCommittedPagePattern = {
      query: Match.string,
    }
    Match.value(snapshot).pipe(
      // This list's latest request was replaced by one from elsewhere (an
      // unlock or sync refreshing the page), which publishes the page itself.
      // No request of the list is left, so the list is ready again; asking
      // again would replace that refresh, and its flow stops on a stale page.
      Match.when(supersededPattern, () => {
        pageInteraction = SecretPageInteractionKind.Ready
      }),
      Match.when(stalePattern, () => {
        return
      }),
      Match.when(committedPattern, () => {
        pageInteraction = SecretPageInteractionKind.Ready
      }),
      Match.exhaustive,
    )
  }

  function loadInteractionPage(
    request: Parameters<typeof vault.loadSecretPage>[0],
  ): void {
    const sequence = ++searchLoadSequence
    pageInteraction = SecretPageInteractionKind.Loading
    void vault.loadSecretPage(request).then((result) => {
      const completion: SecretSearchCompletion = { sequence, result }
      settleSearchPage(completion)
    })
  }

  $effect(() => {
    const query = searchPattern.trim()
    switch (query) {
      case untrack(() => vault.secretQuery):
        switch (untrack(() => pageInteraction)) {
          case SecretPageInteractionKind.Ready:
          case SecretPageInteractionKind.Loading:
            return
          case SecretPageInteractionKind.Debouncing:
          case SecretPageInteractionKind.Failed:
            break
        }
    }
    const sequence = ++searchLoadSequence
    pageInteraction = SecretPageInteractionKind.Debouncing
    const timer = setTimeout(() => {
      switch (sequence) {
        case searchLoadSequence:
          break
        default:
          return
      }
      const pageRequest: Parameters<typeof vault.loadSecretPage>[0] = {
        query,
        requestedOffset: 0,
      }
      loadInteractionPage(pageRequest)
    }, 200)
    return () => clearTimeout(timer)
  })

  const isSecureNoteEditor = $derived(
    addSecretOpen &&
      formSelectedType.kind === SecretTypeSelectionKind.EditingFields &&
      formSelectedType.itemType === SecretType.SecureNote,
  )

  async function copyToClipboard({ text, id, field }: SecretFieldCopy) {
    try {
      await navigator.clipboard.writeText(text)
    } catch (cause) {
      return err(
        new NativeVaultStorageFailure(cause),
      )
    }
    const notice: ClipboardNotice = {
      kind: ClipboardNoticeKind.Visible,
      fieldKey: `${id}-${field}`,
    }
    return ok(notice)
  }

  async function copySecretField(request: SecretFieldCopy): Promise<void> {
    const copied = await copyToClipboard(request)
    if (copied.isErr()) {
      vault.errorMsg = vault.t(copied.error.translationKey)
      return
    }
    const notice = copied.value
    copiedKey = notice
    setTimeout(() => {
      if (
        copiedKey.kind === ClipboardNoticeKind.Visible &&
        copiedKey.fieldKey === notice.fieldKey
      )
        copiedKey = { kind: ClipboardNoticeKind.Hidden }
    }, 2000)
  }

  function secretReveal(itemId: string): SecretReveal {
    const record = decryptedSecrets[itemId]
    return record
      ? { kind: SecretRevealKind.Revealed, record }
      : { kind: SecretRevealKind.Hidden }
  }

  function authenticatorCodePresentation(
    itemId: string,
  ): AuthenticatorCodePresentation {
    const code = authenticatorCodes[itemId]
    return code
      ? { kind: AuthenticatorCodePresentationKind.Visible, code }
      : { kind: AuthenticatorCodePresentationKind.Hidden }
  }

  async function toggleReveal(id: string) {
    const revealing = !(id in decryptedSecrets)
    const toggleSecretExposureArgs: Parameters<SecretExposure['toggle']>[0] = {
      id,
      load: (secretId) => vault.decryptSecret(secretId),
    }
    const exposure = secretExposure
    const toggled = await exposure.toggle(toggleSecretExposureArgs)
    if (toggled.isErr()) {
      vault.errorMsg = vault.t(toggled.error.translationKey)
      return
    }
    if (
      exposure !== secretExposure ||
      toggled.value instanceof VaultOperationStale
    ) return
    decryptedSecrets = toggled.value
    if (revealing) {
      if (
        filteredItems.find((item) => item.id === id)?.type ===
        SecretType.Authenticator
      ) {
        await refreshAuthenticatorCode(id)
      }
    } else if (authenticatorCodes[id]) {
      const nextCodes = { ...authenticatorCodes }
      delete nextCodes[id]
      authenticatorCodes = nextCodes
    }
  }

  async function copySecret(id: string) {
    const revealed = decryptedSecrets[id]
    if (revealed) {
      const copyRequest: Parameters<typeof copyToClipboard>[0] = {
        text: revealed.primaryCredential,
        id,
        field: 'secret',
      }
      const copied = await copyToClipboard(copyRequest)
      if (copied.isErr()) vault.errorMsg = vault.t(copied.error.translationKey)
      return
    }
    const exposureRequest: Parameters<
      SecretExposure['withTransientRecord']
    >[0] = {
      id,
      load: (secretId) => vault.decryptSecret(secretId),
      action: (record) =>
        (() => {
          const copyToClipboardArgs: Parameters<typeof copyToClipboard>[0] = {
            text: record.primaryCredential,
            id,
            field: 'secret',
          }
          return copyToClipboard(copyToClipboardArgs)
        })(),
    }
    const copied = await secretExposure.withTransientRecord(exposureRequest)
    if (copied.isErr()) vault.errorMsg = vault.t(copied.error.translationKey)
  }

  async function refreshAuthenticatorCode(id: string) {
    const code = await vault.currentAuthenticatorCode(id)
    if (code.isErr()) {
      vault.errorMsg = vault.t(code.error.translationKey)
      return
    }
    if (!(id in decryptedSecrets)) return
    authenticatorCodes = { ...authenticatorCodes, [id]: code.value }
  }

  // A container change can hide the focused list control or the compact
  // Back button. Leave normal tab navigation and visible controls alone.
  function retainPaneFocus(event: PaneFocusEvent) {
    const control = event.target
    if (
      event.relatedTarget ||
      !detailOpen ||
      !(control instanceof HTMLElement) ||
      !control.isConnected ||
      control.getClientRects().length
    ) return
    const destination = control.matches('.nk-detail-back')
      ? '.nk-vault-item[aria-expanded="true"]'
      : '.nk-detail-back'
    event.currentTarget.querySelector<HTMLElement>(destination)?.focus()
  }

  /** Select an item for the detail sheet; selecting it again closes it. */
  function toggleExpand(id: string) {
    // Leaving a detail also invalidates any unfinished reveal or edit.
    editLoadSequence += 1
    resetTransientSecretViews()
    selection = isSelected(id)
      ? { kind: SecretSelectionKind.None }
      : { kind: SecretSelectionKind.Selected, id }
    if (
      selection.kind === SecretSelectionKind.Selected &&
      filteredItems.find((item) => item.id === id)?.type === SecretType.Passkey
    ) {
      passkeySelection.select(id)
    } else {
      passkeySelection.clear()
    }
  }

  $effect(() => {
    switch (authenticatorCodeCount) {
      case 0:
        return
    }
    const timer = setInterval(() => {
      const now = Math.floor(Date.now() / 1000)
      const nextCodes = { ...authenticatorCodes }
      for (const [id, current] of Object.entries(authenticatorCodes)) {
        const secondsRemaining = Math.max(0, current.expiresAtUnixSeconds - now)
        if (secondsRemaining === 0) {
          delete nextCodes[id]
          void refreshAuthenticatorCode(id)
        } else {
          nextCodes[id] = {
            ...current,
            secondsRemaining,
          }
        }
      }
      authenticatorCodes = nextCodes
    }, 1000)
    return () => clearInterval(timer)
  })

  $effect(() => {
    // These reads intentionally make the reset reactive to page changes.
    void vault.secretQuery
    void vault.secretPageOffset
    void vault.secretTypeFilter
    resetTransientSecretViews()
  })

  onDestroy(() => {
    if (reportedDetail) onDetailChange(false)
    editLoadSequence += 1
    releaseEditingItem()
    secretExposure.free()
  })
</script>

<div
  class="animate-in fade-in duration-200 {!addSecretOpen || isSecureNoteEditor
    ? 'flex min-h-0 flex-1 flex-col'
    : 'max-sm:flex max-sm:min-h-0 max-sm:flex-1 max-sm:flex-col'}"
  data-testid="vault-panel"
>
  {#if addSecretOpen}
    <div
      class="animate-in min-w-0 max-w-full fade-in slide-in-from-right-2 duration-200 {isSecureNoteEditor
        ? 'flex min-h-0 flex-1 flex-col overflow-hidden'
        : 'max-sm:flex max-sm:min-h-0 max-sm:flex-1 max-sm:flex-col max-sm:overflow-y-auto'}"
      data-testid="add-secret-panel"
      {@attach showPickerStart}
    >
      <!-- The vault's header back leaves the add form; it has none of its own. -->

      <AddSecretForm
        {vault}
        {addEntry}
        {isSaving}
        section={vault.secretSection}
        bind:selectedTypeState={formSelectedType}
        {onAddSecret}
        {onReplaceSecret}
        {onGeneratePassword}
        onCancel={closeAddSecret}
        editor={editingItem}
      />
    </div>
  {:else}
    <div
      class="nk-vault-browser flex min-h-0 min-w-0 flex-1 flex-col gap-4"
      class:nk-detail-open={detailOpen}
      onfocusout={retainPaneFocus}
    >
      <VaultListToolbar
        {vault}
        definition={sectionDefinition}
        {visibleItemCount}
        {sectionEmpty}
        bind:searchPattern
        onSelectSection={selectSection}
        onSelectTypeFilter={selectTypeFilter}
      />

      {#if editRestriction.decision !== VaultEditDecision.Allowed}
        <div
          class="nk-banner nk-banner-warning flex items-start gap-2 p-3 text-sm text-foreground"
          data-testid="secret-edit-blocked-banner"
        >
          <TriangleAlert class="mt-0.5 size-4 shrink-0 text-warning" />
          <p class="text-pretty text-xs text-muted-foreground">
            {editRestriction.reason}
          </p>
        </div>
      {/if}

      {#if filteredItems.length === 0}
        <div
          class="nk-empty flex-1 content-center"
          data-testid="vault-empty-search"
        >
          <span class="nk-tile nk-tile-lg">
            {#if filtersNarrowed}<SearchX class="size-5" />{:else}<Vault
                class="size-5"
              />{/if}
          </span>
          <strong>
            {filtersNarrowed
              ? vault.t(sectionDefinition.copy.noMatchTitleKey)
              : vault.t(sectionDefinition.copy.emptyTitleKey)}
          </strong>
          <span class="max-w-sm text-sm">
            {filtersNarrowed
              ? vault.t(I18N_KEYS.VaultDetailNoMatchBody)
              : vault.t(sectionDefinition.copy.emptyBodyKey)}
          </span>
          {#if sectionEmpty}
            <!-- The page's one lead: the first item. Importing is the
                 smaller alternative, for secrets kept elsewhere. -->
            <div class="nk-empty-actions mt-2 flex flex-wrap items-center justify-center gap-2">
              <Button
                type="button"
                class={phone
                  ? 'h-auto min-h-11 min-w-0 flex-1 px-2 whitespace-normal font-semibold'
                  : 'min-h-11'}
                data-testid="add-secret-btn"
                disabled={editsBlocked}
                onclick={openAddSecret}
              >
                <Plus class="size-4" aria-hidden="true" />
                {vault.t(sectionDefinition.copy.addKey)}
              </Button>
              {#if sectionDefinition.section === SecretCategory.Secrets}
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  class={phone ? 'h-auto min-h-11 px-2 text-[13px]' : 'min-h-11'}
                  data-testid="vault-empty-import"
                  onclick={onImport}
                >
                  <Import class="size-3.5" aria-hidden="true" />
                  {vault.t(phone ? I18N_KEYS.WorkspaceMobileImport : I18N_KEYS.WorkspaceVaultPanelImport)}
                </Button>
              {/if}
            </div>
          {/if}
        </div>
      {:else}
        <div
          class="nk-vault-grid"
          style:--nk-vault-rows={String(listLayout.rows)}
          aria-label={vault.t(sectionDefinition.copy.listKey)}
          data-testid="vault-secret-list"
        >
          {#each listLayout.groups as group (group.site)}
            <div class="contents" data-testid="vault-site-group">
              {#if group.heading}
                <div
                  class="nk-vault-group-head"
                  style:grid-row={String(group.headRow)}
                  data-edge={group.headRow === 1 ? 'first' : 'inner'}
                >
                  <span class="truncate">{group.site}</span>
                  <span class="nk-tag">{group.entries.length}</span>
                </div>
              {/if}
              {#each group.entries as entry (entry.item.id)}
                <SecretDetailRow
                  item={entry.item}
                  row={entry.row}
                  first={entry.first}
                  {pageInteraction}
                  expanded={isSelected(entry.item.id)}
                  reveal={secretReveal(entry.item.id)}
                  authenticatorCode={authenticatorCodePresentation(
                    entry.item.id,
                  )}
                  passkeyDetails={passkeySelection.detailsFor(entry.item.id)}
                  secretHistory={passkeySelection.historyFor(entry.item.id)}
                  copiedNotice={copiedKey}
                  onToggleExpand={toggleExpand}
                  onToggleReveal={toggleReveal}
                  onEditItem={openEditItem}
                  {editRestriction}
                  {onDeleteSecret}
                  onCopyToClipboard={copySecretField}
                  onCopySecret={copySecret}
                  {vault}
                />
              {/each}
            </div>
          {/each}
          {#if !detailOpen}
            <div
              class="nk-frame-sheet nk-secret-detail-pane nk-secret-detail-idle nk-empty"
              data-testid="secret-detail-idle"
            >
              <span class="nk-tile nk-tile-lg"
                ><MousePointerClick class="size-5" /></span
              >
              <strong>{vault.t(I18N_KEYS.VaultDetailPickTitle)}</strong>
              <span class="max-w-xs text-sm"
                >{vault.t(I18N_KEYS.VaultDetailPickBody)}</span
              >
            </div>
          {/if}
        </div>
        {#if vault.secretTotal > vault.secretPageSize}
          <VaultListPagination {vault} />
        {/if}
      {/if}
    </div>
  {/if}
</div>
