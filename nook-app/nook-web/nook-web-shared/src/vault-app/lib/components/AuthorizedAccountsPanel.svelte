<!--
The accounts authorized on a shared provider target: the Drive vault
folder's permissions or the iCloud share's participants. Drive accounts are
added and removed here; iCloud participants are managed in Apple's sharing
sheet. With `selectable`, the list only picks one account with write access
for a device invite; accounts are managed on the Sync page it links to.
-->
<script lang="ts">
  import { untrack } from 'svelte'
  import { err, ok } from 'neverthrow'
  import {
    PanelStateKind,
    type AccountListRefresh,
    type PanelState,
  } from './authorized-accounts-panel-state'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import {
    ChevronDown,
    RefreshCw,
    UserMinus,
    UserPlus,
    Users,
  } from '@lucide/svelte'
  import { Button } from '$lib/components/ui/button'
  import type { AuthorizedAccount } from '$app-wasm'
  import type { OAuthFileProvider } from '$lib/auth/providers'
  import { SharedProviderAccountsOf } from '$lib/components/shared-provider-accounts'
  import {
    SharedJoinerSelectionKind,
    SharedJoinerSelections,
    type SharedJoinerSelection,
    type SharedJoinerReconciliation,
  } from '$lib/vault/shared-joiner-selection'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    AuthorizedAccountsSource,
    authorizedAccountsClient,
  } from '$lib/vault/authorized-accounts'
  import { VaultOAuthActions } from '$lib/vault/oauth'

  let {
    vault,
    payload,
    shareTitle,
    selectable = false,
    guided = false,
    pickerOpen = $bindable(false),
    selection = $bindable(SharedJoinerSelections.NONE),
    disabled = false,
    onManageAccounts,
  }: {
    vault: VaultState
    /** The saved provider whose shared target lists the accounts. */
    payload: OAuthFileProvider
    /** Title Apple's sharing sheet shows for the iCloud share. */
    shareTitle: string
    /** Pick one account with write access for a device invite. */
    selectable?: boolean
    guided?: boolean
    pickerOpen?: boolean
    /** The account a device invite names; a manage list picks none. */
    selection: SharedJoinerSelection
    disabled?: boolean
    /** Where a picker sends the user to authorize another account. */
    onManageAccounts?: () => void
  } = $props()

  let panel = $state<PanelState>({ kind: PanelStateKind.Loading })
  let newEmail = $state('')
  let busy = $state(false)
  let actionError = $state('')
  const fieldId = $props.id()
  let loadRevision = 0
  let listedTarget = ''
  let browsingRadios = false
  let pointerGesture = false
  let picker = $state<HTMLFieldSetElement>()
  let trigger = $state<HTMLButtonElement>()

  function closePicker(event: KeyboardEvent): void {
    if (!pickerOpen || event.key !== 'Escape') return
    event.preventDefault()
    event.stopPropagation()
    pickerOpen = false
    trigger?.focus()
  }

  function confirmsAccount(event: KeyboardEvent): boolean {
    browsingRadios = event.key.startsWith('Arrow')
    closePicker(event)
    if (event.key !== 'Enter' && event.key !== ' ') return false
    event.preventDefault()
    return true
  }

  function dismissOutside(target: Event['target']): void {
    if (pickerOpen && target instanceof Node && !picker?.contains(target))
      pickerOpen = false
  }

  const isICloud = $derived(payload.preset === 'icloud')
  const accounts = $derived(
    panel.kind === PanelStateKind.Ready ? panel.accounts.accounts : [],
  )

  function invitable(account: AuthorizedAccount): boolean {
    if (panel.kind !== PanelStateKind.Ready) return false
    const choice: Parameters<typeof authorizedAccountsClient.inviteAccount>[0] =
      { accounts: panel.accounts, email: account.email }
    return authorizedAccountsClient.inviteAccount(choice).isOk()
  }

  function roleLabel(account: AuthorizedAccount): string {
    switch (account.role) {
      case 'owner':
        return vault.t(I18N_KEYS.AuthorizedAccountsRoleOwner)
      case 'writer':
        return vault.t(I18N_KEYS.AuthorizedAccountsRoleWriter)
      case 'reader':
        return vault.t(I18N_KEYS.AuthorizedAccountsRoleReader)
    }
  }

  /** An invited account shows that it has not joined yet; others their role. */
  function accessLabel(account: AuthorizedAccount): string {
    switch (account.status) {
      case 'invited':
        return vault.t(I18N_KEYS.AuthorizedAccountsStatusInvited)
      case 'active':
        return roleLabel(account)
    }
  }

  function removeLabel(account: AuthorizedAccount): string {
    const removeArgs: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.AuthorizedAccountsRemove,
      replacements: { email: account.email },
    }
    return vault.t(removeArgs)
  }

  /** Keep the picked account only while the refreshed list still allows it. */
  function settle({ listed, access }: AccountListRefresh) {
    if (listed.isErr()) {
      actionError = vault.t(listed.error.translationKey)
      return
    }
    panel = { kind: PanelStateKind.Ready, access, accounts: listed.value }
    if (!selectable) return
    const reconciliation: SharedJoinerReconciliation = {
      selection,
      accounts: listed.value,
    }
    selection = SharedJoinerSelections.reconcile(reconciliation)
  }

  async function load() {
    const revision = ++loadRevision
    const target = targetKey
    const previous =
      listedTarget === target ? selection : SharedJoinerSelections.NONE
    if (guided) selection = SharedJoinerSelections.NONE
    panel = { kind: PanelStateKind.Loading }
    actionError = ''
    const access = await authorizedAccountsClient.access(payload)
    if (revision !== loadRevision || target !== targetKey) return
    if (access.isErr()) {
      panel = {
        kind: PanelStateKind.Failed,
        message: vault.t(access.error.translationKey),
      }
      if (guided) pickerOpen = true
      return
    }
    const listed = await authorizedAccountsClient.list(access.value)
    if (revision !== loadRevision || target !== targetKey) return
    if (listed.isErr()) {
      panel = {
        kind: PanelStateKind.Failed,
        message: vault.t(listed.error.translationKey),
      }
      if (guided) pickerOpen = true
      return
    }
    const refresh: AccountListRefresh = { listed, access: access.value }
    if (guided) selection = previous
    listedTarget = target
    settle(refresh)
    if (guided && !listed.value.accounts.some(invitable)) pickerOpen = true
  }

  async function addAccount() {
    if (panel.kind !== PanelStateKind.Ready || busy) return
    const access = panel.access
    busy = true
    actionError = ''
    try {
      const change: Parameters<typeof authorizedAccountsClient.add>[0] = {
        access,
        email: newEmail,
      }
      const added = await authorizedAccountsClient.add(change)
      if (added.isErr()) {
        const failed: AccountListRefresh = { listed: err(added.error), access }
        settle(failed)
        return
      }
      const refresh: AccountListRefresh = {
        listed: ok(added.value.accounts),
        access: added.value.access,
      }
      settle(refresh)
      newEmail = ''
      // Keep the wider grant so this provider's sync reads the new
      // account's events without waiting for the next token refresh.
      if (payload.preset === 'google-drive') {
        const adoption: Parameters<
          VaultOAuthActions['adoptGoogleProviderTokens']
        >[0] = { drive: payload, tokens: added.value.tokens }
        const kept = await new VaultOAuthActions(
          vault,
        ).adoptGoogleProviderTokens(adoption)
        if (kept.isErr()) actionError = vault.t(kept.error.translationKey)
      }
    } finally {
      busy = false
    }
  }

  async function removeAccount(account: AuthorizedAccount) {
    if (panel.kind !== PanelStateKind.Ready || busy) return
    const access = panel.access
    busy = true
    actionError = ''
    try {
      const change: Parameters<typeof authorizedAccountsClient.remove>[0] = {
        access,
        email: account.email,
      }
      const refresh: AccountListRefresh = {
        listed: await authorizedAccountsClient.remove(change),
        access,
      }
      settle(refresh)
    } finally {
      busy = false
    }
  }

  async function manageICloud() {
    if (panel.kind !== PanelStateKind.Ready || busy) return
    const access = panel.access
    if (access.source !== AuthorizedAccountsSource.ICloud) return
    busy = true
    actionError = ''
    try {
      const request: Parameters<
        typeof authorizedAccountsClient.manageICloud
      >[0] = { target: access.target, title: shareTitle }
      const refresh: AccountListRefresh = {
        listed: await authorizedAccountsClient.manageICloud(request),
        access,
      }
      settle(refresh)
    } finally {
      busy = false
    }
  }

  function pick(account: AuthorizedAccount) {
    if (panel.kind !== PanelStateKind.Ready || disabled) return
    const choice: Parameters<typeof authorizedAccountsClient.inviteAccount>[0] =
      { accounts: panel.accounts, email: account.email }
    const picked = authorizedAccountsClient.inviteAccount(choice)
    if (picked.isErr()) {
      actionError = vault.t(picked.error.translationKey)
      return
    }
    actionError = ''
    selection = SharedJoinerSelections.selected(picked.value)
    if (guided && !browsingRadios) {
      pickerOpen = false
      trigger?.focus()
    }
  }

  // Reload only when the shared target changes, not on every parent render.
  const targetKey = $derived(SharedProviderAccountsOf.targetKey(payload))

  $effect(() => {
    void targetKey
    untrack(() => {
      pickerOpen = guided
      void load()
    })
  })
</script>

<svelte:window
  onpointerdown={() => {
    browsingRadios = false
    pointerGesture = pickerOpen
  }}
  onpointercancel={() => (pointerGesture = false)}
  onkeydown={() => (pointerGesture = false)}
  onclick={(event: MouseEvent) => {
    // A click that opens this screen started before its picker existed.
    if (!pointerGesture) return
    pointerGesture = false
    dismissOutside(event.target)
  }}
/>
<section
  class="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-3"
  data-testid="authorized-accounts"
>
  {#if guided}
    <fieldset
      class="guided-accounts"
      bind:this={picker}
      onfocusout={(event) => {
        // Collapsing a sibling on pointerdown or pointer-driven focusout moves
        // the intended target before release. Dismiss on the actual click.
        if (!pointerGesture) dismissOutside(event.relatedTarget)
      }}
    >
      <legend class="sr-only">{vault.t(I18N_KEYS.AddDeviceAccountLabel)}</legend
      >
      <button
        type="button"
        class="account-field"
        data-testid="guided-account-picker"
        bind:this={trigger}
        {disabled}
        aria-expanded={pickerOpen}
        aria-controls={fieldId}
        onclick={() => (pickerOpen = !pickerOpen)}
        onkeydown={closePicker}
      >
        <span>
          {#if selection.kind === SharedJoinerSelectionKind.Selected}
            <span class="field-label"
              >{vault.t(I18N_KEYS.AddDeviceAccountLabel)}</span
            >
            {selection.email}
          {:else}
            {vault.t(I18N_KEYS.AddDeviceChooseAccount)}
          {/if}
        </span>
        <ChevronDown size={17} aria-hidden="true" />
      </button>
      {#if panel.kind === PanelStateKind.Loading}
        <p role="status" data-testid="authorized-accounts-loading">
          {vault.t(I18N_KEYS.AuthorizedAccountsLoading)}
        </p>
      {:else if panel.kind === PanelStateKind.Failed}
        <p role="alert" data-testid="authorized-accounts-error">
          {panel.message}
        </p>
      {:else if !accounts.length}
        <p role="status" data-testid="authorized-accounts-empty">
          {vault.t(I18N_KEYS.AuthorizedAccountsEmpty)}
        </p>
      {:else if !accounts.some(invitable)}
        <p role="status" data-testid="authorized-accounts-access-needed">
          {vault.t(I18N_KEYS.AddDeviceAccountAccessNeeded)}
        </p>
      {/if}
      <div id={fieldId} class="account-options" hidden={!pickerOpen}>
        {#if panel.kind === PanelStateKind.Ready && accounts.length}
          <div data-testid="authorized-accounts-list">
            {#each accounts as account (account.accessId)}
              {@const allowed = invitable(account)}
              <label>
                <input
                  type="radio"
                  name="{fieldId}-account"
                  checked={allowed &&
                    selection.kind === SharedJoinerSelectionKind.Selected &&
                    selection.email === account.email}
                  disabled={!allowed || disabled}
                  data-testid="authorized-account-pick-{account.email}"
                  onkeydown={(event) => {
                    if (confirmsAccount(event)) pick(account)
                  }}
                  onchange={() => pick(account)}
                />
                <span>{account.email}</span>
                {#if !allowed}<small>{accessLabel(account)}</small>{/if}
              </label>
            {/each}
          </div>
        {/if}
        <div class="account-tools">
          <button
            type="button"
            class="device-setup-secondary"
            data-testid="authorized-accounts-refresh"
            disabled={disabled || panel.kind === PanelStateKind.Loading}
            onkeydown={closePicker}
            onclick={() => void load()}
          >
            <RefreshCw size={14} aria-hidden="true" />{vault.t(
              I18N_KEYS.AuthorizedAccountsRefresh,
            )}
          </button>
          {#if onManageAccounts}
            <button
              type="button"
              class="device-setup-secondary"
              {disabled}
              data-testid="authorized-accounts-manage-link"
              onkeydown={closePicker}
              onclick={onManageAccounts}
              >{vault.t(I18N_KEYS.AddDeviceAnotherAccount)}</button
            >
          {/if}
        </div>
      </div>
    </fieldset>
  {:else}
    <header class="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-1.5">
      <div class="flex items-center gap-2">
        <h4 class="nk-subpanel-head min-w-0 flex-1">
          <Users class="size-3.5 shrink-0" aria-hidden="true" />
          {vault.t(I18N_KEYS.AuthorizedAccountsTitle)}
        </h4>
        <button
          type="button"
          class="grid size-7 shrink-0 place-items-center text-muted-foreground transition-colors hover:text-foreground disabled:opacity-50"
          disabled={busy || disabled || panel.kind === PanelStateKind.Loading}
          aria-label={vault.t(I18N_KEYS.AuthorizedAccountsRefresh)}
          title={vault.t(I18N_KEYS.AuthorizedAccountsRefresh)}
          data-testid="authorized-accounts-refresh"
          onclick={() => void load()}
        >
          <RefreshCw
            class="size-3.5 {panel.kind === PanelStateKind.Loading
              ? 'animate-spin'
              : ''}"
          />
        </button>
      </div>
      <p class="text-xs text-pretty text-muted-foreground">
        {vault.t(
          selectable
            ? I18N_KEYS.AuthorizedAccountsPickDescription
            : isICloud
              ? I18N_KEYS.AuthorizedAccountsIcloudDescription
              : I18N_KEYS.AuthorizedAccountsDriveDescription,
        )}
      </p>
    </header>

    {#if panel.kind === PanelStateKind.Loading}
      <p
        class="text-xs text-muted-foreground"
        data-testid="authorized-accounts-loading"
      >
        {vault.t(I18N_KEYS.AuthorizedAccountsLoading)}
      </p>
    {:else if panel.kind === PanelStateKind.Failed}
      <p
        class="text-xs text-destructive"
        data-testid="authorized-accounts-error"
      >
        {panel.message}
      </p>
    {:else}
      {#if accounts.length === 0}
        <p
          class="text-xs text-muted-foreground"
          data-testid="authorized-accounts-empty"
        >
          {vault.t(I18N_KEYS.AuthorizedAccountsEmpty)}
        </p>
      {:else}
        <ul
          class="grid divide-y divide-border/60 border-y border-border/60"
          role={selectable ? 'radiogroup' : 'list'}
          aria-label={vault.t(I18N_KEYS.AuthorizedAccountsTitle)}
          data-testid="authorized-accounts-list"
        >
          {#each accounts as account (account.accessId)}
            {@const canPick = selectable && invitable(account)}
            {@const selected =
              canPick &&
              selection.kind === SharedJoinerSelectionKind.Selected &&
              selection.email === account.email}
            <li class="flex min-h-11 items-center gap-3 py-1.5 text-sm">
              {#if selectable}
                <button
                  type="button"
                  role="radio"
                  aria-checked={selected}
                  class="flex min-w-0 flex-1 items-center gap-3 text-left disabled:opacity-50"
                  disabled={!canPick || busy || disabled}
                  data-testid="authorized-account-pick-{account.email}"
                  onclick={() => pick(account)}
                >
                  <span
                    class="inline-flex size-[18px] shrink-0 items-center justify-center border-2 {selected
                      ? 'border-foreground'
                      : 'border-muted-foreground/35'}"
                    aria-hidden="true"
                  >
                    {#if selected}
                      <span class="size-2 bg-foreground"></span>
                    {/if}
                  </span>
                  <span class="min-w-0 flex-1 truncate text-foreground"
                    >{account.email}</span
                  >
                </button>
              {:else}
                <span
                  class="min-w-0 flex-1 truncate text-foreground"
                  data-testid="authorized-account-{account.email}"
                  >{account.email}</span
                >
              {/if}
              <span
                class="shrink-0 text-[11px] uppercase tracking-wide text-muted-foreground"
              >
                {accessLabel(account)}
              </span>
              {#if !selectable && !isICloud && account.role !== 'owner'}
                <button
                  type="button"
                  class="grid size-7 shrink-0 place-items-center text-muted-foreground transition-colors hover:text-destructive disabled:opacity-50"
                  disabled={busy || disabled}
                  aria-label={removeLabel(account)}
                  title={removeLabel(account)}
                  data-testid="authorized-account-remove-{account.email}"
                  onclick={() => void removeAccount(account)}
                >
                  <UserMinus class="size-4" />
                </button>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}

      {#if selectable}
        {#if onManageAccounts}
          <button
            type="button"
            class="min-w-0 max-w-full justify-self-start text-left text-xs text-muted-foreground underline underline-offset-4 hover:text-foreground"
            data-testid="authorized-accounts-manage-link"
            onclick={onManageAccounts}
          >
            {vault.t(I18N_KEYS.AuthorizedAccountsManageLink)}
          </button>
        {/if}
      {:else if isICloud}
        <Button
          type="button"
          size="sm"
          variant="outline"
          class="justify-self-start"
          disabled={busy || disabled}
          data-testid="authorized-accounts-manage-icloud"
          onclick={() => void manageICloud()}
        >
          <UserPlus class="size-4" />
          {vault.t(I18N_KEYS.AuthorizedAccountsManageIcloud)}
        </Button>
      {:else}
        <form
          class="grid gap-1.5"
          onsubmit={(event) => {
            event.preventDefault()
            void addAccount()
          }}
        >
          <label
            class="text-xs text-muted-foreground"
            for="authorized-account-email"
          >
            {vault.t(I18N_KEYS.AuthorizedAccountsAddLabel)}
          </label>
          <div class="flex items-stretch gap-2">
            <input
              id="authorized-account-email"
              type="email"
              bind:value={newEmail}
              autocomplete="email"
              disabled={busy || disabled}
              placeholder={vault.t(I18N_KEYS.AuthorizedAccountsAddPlaceholder)}
              data-testid="authorized-account-email-input"
              class="flex h-9 min-w-0 flex-1 rounded-md border border-border bg-background px-3 py-2 text-sm text-foreground placeholder:text-muted-foreground/50 focus:outline-hidden focus:ring-2 focus:ring-ring"
            />
            <Button
              type="submit"
              size="sm"
              variant="outline"
              class="h-9 shrink-0"
              disabled={busy || disabled || !newEmail.trim()}
              data-testid="authorized-account-add-btn"
            >
              {#if busy}
                <RefreshCw class="size-4 animate-spin" />
                {vault.t(I18N_KEYS.AuthorizedAccountsAdding)}
              {:else}
                <UserPlus class="size-4" />
                {vault.t(I18N_KEYS.AuthorizedAccountsAdd)}
              {/if}
            </Button>
          </div>
          <p
            class="text-[11px] text-pretty text-muted-foreground"
            data-testid="authorized-accounts-read-access-hint"
          >
            {vault.t(I18N_KEYS.AuthorizedAccountsDriveReadAccessHint)}
          </p>
        </form>
      {/if}
    {/if}
  {/if}
  {#if actionError}
    <p
      class="text-xs text-destructive"
      data-testid="authorized-accounts-action-error"
    >
      {actionError}
    </p>
  {/if}
</section>

<style>
  .guided-accounts {
    min-width: 0;
  }
  .account-field {
    width: 100%;
    min-height: 48px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    padding: 0.65rem 0.875rem;
    background: var(--setup-canvas);
    border: 1px solid var(--setup-dim);
    color: var(--setup-ink);
    text-align: start;
  }
  .account-field > span {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .account-field :global(svg) {
    flex: none;
  }
  .account-field[aria-expanded='true'] :global(svg) {
    transform: rotate(180deg);
  }
  .account-field:focus-visible {
    outline: 2px solid var(--setup-signal);
    outline-offset: 2px;
  }
  .field-label {
    display: block;
    font-size: 0.75rem;
    color: var(--setup-quiet);
  }
  .account-options {
    padding: 0.25rem 0.875rem;
    border: 1px solid var(--setup-dim);
    border-top: 0;
  }
  .account-tools {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0 1rem;
  }
  .account-tools button {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
  }
  .guided-accounts label {
    display: flex;
    gap: 0.65rem;
    align-items: center;
    min-height: 44px;
    cursor: pointer;
  }
  .guided-accounts input {
    flex: none;
    accent-color: var(--setup-ink);
  }
  .guided-accounts label span {
    overflow-wrap: anywhere;
  }
  .guided-accounts small,
  .guided-accounts p {
    font-size: 0.875rem;
    color: var(--setup-quiet);
  }
</style>
