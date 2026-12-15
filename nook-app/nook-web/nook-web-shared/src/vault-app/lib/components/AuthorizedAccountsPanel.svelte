<!--
The accounts authorized on a shared provider target: the Drive vault
folder's permissions or the iCloud share's participants. Drive accounts are
added and removed here; iCloud participants are managed in Apple's sharing
sheet. With `selectable`, the list picks one account with write access for a
device invite; the guided invite can also add the account it is about to invite.
-->
<script lang="ts">
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
  import DeviceChoiceRow from '$lib/components/add-device/DeviceChoiceRow.svelte'
  import { Input } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { tick, untrack } from 'svelte'
  import { err, ok } from 'neverthrow'
  import {
    PanelStateKind,
    type AccountListRefresh,
    type PanelState,
  } from './authorized-accounts-panel-state'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import {
    RefreshCw,
    UserMinus,
    UserPlus,
    Users,
    X,
  } from '@lucide/svelte'
  import { Button } from '$lib/components/ui/button'
  import {
    classify_drive_invite_recipient,
    type AuthorizedAccount,
  } from '$app-wasm'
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
    shareDrive = false,
    selection = $bindable(SharedJoinerSelections.NONE),
    disabled = false,
  }: {
    vault: VaultState
    /** The saved provider whose shared target lists the accounts. */
    payload: OAuthFileProvider
    /** Title Apple's sharing sheet shows for the iCloud share. */
    shareTitle: string
    /** Pick one account with write access for a device invite. */
    selectable?: boolean
    guided?: boolean
    shareDrive?: boolean
    /** The account a device invite names; a manage list picks none. */
    selection: SharedJoinerSelection
    disabled?: boolean
  } = $props()

  let panel = $state<PanelState>({ kind: PanelStateKind.Loading })
  let newEmail = $state('')
  let busy = $state(false)
  let actionError = $state('')
  let addingAccount = $state(false)
  let pending = $state<AuthorizedAccount | false>(false)
  let reviewing = $state(false)
  const reviewEmail = $derived(reviewing ? newEmail.trim() : (pending && pending.email))
  const warning = $derived.by(() => {
    if (!reviewEmail) return ''
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.AddDeviceDriveWarning,
      replacements: { account: reviewEmail },
    }
    return vault.t(request)
  })

  function reviewAccount() {
    if (disabled || busy || !shareDrive) return
    if (recipient(newEmail) !== 'other') {
      actionError = vault.t(I18N_KEYS.AddDeviceShareHintDrive)
      return
    }
    actionError = ''
    reviewing = true
  }

  function reviewPick(account: AuthorizedAccount) {
    if (!eligible(account.email)) return
    if (isICloud || !shareDrive) {
      pick(account)
      return
    }
    selection = SharedJoinerSelections.NONE
    actionError = ''
    pending = account
  }

  function confirmShare() {
    if (disabled || busy) return
    if (pending) {
      pick(pending)
      pending = false
    } else if (reviewing && shareDrive && recipient(newEmail) === 'other') {
      reviewing = false
      void addAccount()
    }
  }
  const emailInput = new FormControlFocus<HTMLInputElement>()

  async function openAdd(): Promise<void> {
    selection = SharedJoinerSelections.NONE
    pending = false
    addingAccount = true
    await tick()
    emailInput.focus()
  }

  function closeAdd(): void {
    addingAccount = false
    reviewing = false
    newEmail = ''
  }

  function addKeys(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault()
      event.stopPropagation()
      closeAdd()
    } else if (event.key === 'Enter') {
      // The enclosing invite form must never bypass the sharing review.
      event.preventDefault()
      if (guided) reviewAccount()
      else if (newEmail.trim()) void addAccount()
    }
  }
  const fieldId = $props.id()
  let loadRevision = 0
  let listedTarget = ''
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

  function recipient(email: string): ReturnType<typeof classify_drive_invite_recipient> {
    if (panel.kind !== PanelStateKind.Ready ||
        panel.access.source !== AuthorizedAccountsSource.GoogleDrive)
      return 'unavailable'
    return classify_drive_invite_recipient(panel.access.accountHint, email)
  }

  const driveIdentityMissing = $derived(
    panel.kind === PanelStateKind.Ready &&
      panel.access.source === AuthorizedAccountsSource.GoogleDrive &&
      recipient(panel.access.accountHint) === 'unavailable',
  )

  function eligible(email: string): boolean {
    if (!guided || isICloud) return true
    return recipient(email) === (shareDrive ? 'other' : 'same')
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
    const checked = SharedJoinerSelections.reconcile(reconciliation)
    selection = checked.kind === SharedJoinerSelectionKind.Selected && eligible(checked.email)
      ? checked
      : SharedJoinerSelections.NONE
  }

  async function load() {
    pending = false
    closeAdd()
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
      return
    }
    const listed = await authorizedAccountsClient.list(access.value)
    if (revision !== loadRevision || target !== targetKey) return
    if (listed.isErr()) {
      panel = {
        kind: PanelStateKind.Failed,
        message: vault.t(listed.error.translationKey),
      }
      return
    }
    const refresh: AccountListRefresh = { listed, access: access.value }
    if (guided) selection = previous
    listedTarget = target
    settle(refresh)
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
      const email = newEmail
      settle(refresh)
      newEmail = ''
      if (guided) {
        // The account was added to invite it: pick it for this device.
        addingAccount = false
        const account = added.value.accounts.accounts.find(
          (entry) => classify_drive_invite_recipient(email, entry.email) === 'same',
        )
        if (account && invitable(account)) pick(account)
      }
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
    if (panel.kind !== PanelStateKind.Ready || disabled || !eligible(account.email)) return
    const choice: Parameters<typeof authorizedAccountsClient.inviteAccount>[0] =
      { accounts: panel.accounts, email: account.email }
    const picked = authorizedAccountsClient.inviteAccount(choice)
    if (picked.isErr()) {
      actionError = vault.t(picked.error.translationKey)
      return
    }
    actionError = ''
    selection = SharedJoinerSelections.selected(picked.value)
  }

  // Reload only when the shared target changes, not on every parent render.
  const targetKey = $derived(SharedProviderAccountsOf.targetKey(payload))

  $effect(() => {
    void targetKey
    untrack(() => {
      void load()
    })
  })
</script>

<section
  class="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-3"
  data-testid="authorized-accounts"
>
  {#if guided}
    <fieldset
      class="guided-accounts"
      data-testid="guided-account-picker"
      {disabled}
    >
      <legend class="sr-only">{vault.t(I18N_KEYS.AddDeviceAccountLabel)}</legend
      >
      {#if panel.kind === PanelStateKind.Loading}
        <p role="status" data-testid="authorized-accounts-loading">
          {vault.t(I18N_KEYS.AuthorizedAccountsLoading)}
        </p>
      {:else if panel.kind === PanelStateKind.Failed}
        <p role="alert" data-testid="authorized-accounts-error">
          {panel.message}
        </p>
        <Button
          variant="setup-secondary"
          class="account-retry"
          data-testid="authorized-accounts-retry"
          {disabled}
          onclick={() => void load()}
          >{vault.t(I18N_KEYS.DevicesAccessTryAgain)}</Button
        >
      {:else}
        {#if driveIdentityMissing}
          <p role="alert" data-testid="drive-identity-required">
            {vault.t(I18N_KEYS.AuthorizedAccountsSignInRequired)}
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
        <p class="share-hint" data-testid="authorized-accounts-share-hint">
          {vault.t(
            isICloud
              ? I18N_KEYS.AddDeviceShareHintIcloud
              : shareDrive
                ? I18N_KEYS.AddDeviceShareHintDrive
                : I18N_KEYS.AddDeviceDrivePrivate,
          )}
        </p>
        {#if accounts.length}
          <div class="account-list" data-testid="authorized-accounts-list">
            {#each accounts as account (account.accessId)}
              {@const allowed = invitable(account) && eligible(account.email)}
              <DeviceChoiceRow
                class={['account-row', { blocked: !allowed }]}
                name="{fieldId}-account"
                checked={allowed && ((pending && pending.email) === account.email ||
                  (selection.kind === SharedJoinerSelectionKind.Selected &&
                    selection.email === account.email))}
                disabled={!allowed || disabled || busy || addingAccount}
                aria-labelledby="{fieldId}-{account.accessId}-email"
                aria-describedby="{fieldId}-{account.accessId}-role"
                data-testid="authorized-account-pick-{account.email}"
                onchange={() => reviewPick(account)}
              >
                <span class="account-initial" aria-hidden="true"
                  >{account.email.charAt(0).toUpperCase()}</span
                >
                <span class="account-text">
                  <span id="{fieldId}-{account.accessId}-email"
                    >{account.email}</span
                  >
                  <small
                    id="{fieldId}-{account.accessId}-role"
                    class="account-role"
                    >{accessLabel(account)}{#if recipient(account.email) === 'same'}
                      · {vault.t(I18N_KEYS.AddDeviceAccountYou)}{/if}</small
                  >
                </span>
              </DeviceChoiceRow>
            {/each}
          </div>
        {/if}
        {#if isICloud}
          <Button
            variant="plain"
            class="add-person"
            disabled={busy || disabled}
            data-testid="authorized-accounts-manage-icloud"
            onclick={() => void manageICloud()}
          >
            <UserPlus size={16} aria-hidden="true" />
            {vault.t(I18N_KEYS.AuthorizedAccountsManageIcloud)}
          </Button>
        {:else if shareDrive && !driveIdentityMissing && !addingAccount}
          <Button
            variant="plain"
            class="add-person"
            disabled={busy || disabled}
            data-testid="authorized-accounts-add-open"
            onclick={() => void openAdd()}
          >
            <UserPlus size={16} aria-hidden="true" />
            {vault.t(I18N_KEYS.AddDeviceAddAccount)}
          </Button>
        {/if}
        {#if addingAccount && !isICloud && !reviewing}
          <div
            class="add-account"
            role="group"
            aria-labelledby="{fieldId}-add-label"
          >
            <Label variant="plain" id="{fieldId}-add-label" for="{fieldId}-email"
              >{vault.t(I18N_KEYS.AuthorizedAccountsAddLabel)}</Label
            >
            <div class="add-row">
              <Input
                variant="plain"
                id="{fieldId}-email"
                type="email"
                {@attach emailInput.attach}
                bind:value={newEmail}
                autocomplete="email"
                disabled={busy || disabled}
                placeholder={vault.t(I18N_KEYS.AuthorizedAccountsAddPlaceholder)}
                data-testid="authorized-account-email-input"
                onkeydown={addKeys}
              />
              <Button
                variant="setup"
                class="add-submit"
                disabled={busy || disabled || !newEmail.trim()}
                data-testid="authorized-account-add-btn"
                onclick={reviewAccount}
              >
                {#if busy}
                  <RefreshCw
                    size={16}
                    class="motion-safe:animate-spin"
                    aria-hidden="true"
                  />
                  {vault.t(I18N_KEYS.AuthorizedAccountsAdding)}
                {:else}
                  {vault.t(I18N_KEYS.AuthorizedAccountsAdd)}
                {/if}
              </Button>
              <Button
                variant="plain"
                class="add-cancel"
                aria-label={vault.t(I18N_KEYS.CommonCancel)}
                title={vault.t(I18N_KEYS.CommonCancel)}
                disabled={busy}
                onclick={closeAdd}><X size={18} aria-hidden="true" /></Button
              >
            </div>
            <small data-testid="authorized-accounts-read-access-hint"
              >{vault.t(I18N_KEYS.AuthorizedAccountsDriveReadAccessHint)}</small
            >
          </div>
        {/if}
      {/if}
      {#if reviewEmail}
          <div class="grid gap-2 border border-border p-3" data-testid="drive-share-review">
            <p class="break-words text-sm">{warning}</p>
            <div class="flex flex-wrap gap-3">
              <Button type="button" variant="setup" disabled={busy || disabled}
                data-testid="drive-share-confirm" onclick={confirmShare}>
                {vault.t(I18N_KEYS.AddDeviceConfirmShare)}
              </Button>
              <Button type="button" variant="setup-secondary" disabled={busy || disabled}
                data-testid="drive-share-cancel" onclick={() => {
                  pending = false
                  reviewing = false
                }}>
                {vault.t(I18N_KEYS.CommonCancel)}
              </Button>
            </div>
          </div>
      {/if}
    </fieldset>
  {:else}
    <header class="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-1.5">
      <div class="flex items-center gap-2">
        <h4 class="nk-subpanel-head min-w-0 flex-1">
          <Users class="size-3.5 shrink-0" aria-hidden="true" />
          {vault.t(I18N_KEYS.AuthorizedAccountsTitle)}
        </h4>
        <Button
          variant="plain"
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
        </Button>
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
                <Button
                  variant="plain"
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
                </Button>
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
                <Button
                  variant="plain"
                  class="grid size-7 shrink-0 place-items-center text-muted-foreground transition-colors hover:text-destructive disabled:opacity-50"
                  disabled={busy || disabled}
                  aria-label={removeLabel(account)}
                  title={removeLabel(account)}
                  data-testid="authorized-account-remove-{account.email}"
                  onclick={() => void removeAccount(account)}
                >
                  <UserMinus class="size-4" />
                </Button>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}

      {#if selectable}
        <!-- An invite only picks among accounts that already have access. -->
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
          <Label
            variant="plain"
            class="text-xs text-muted-foreground"
            for="authorized-account-email"
          >
            {vault.t(I18N_KEYS.AuthorizedAccountsAddLabel)}
          </Label>
          <div class="flex items-stretch gap-2">
            <Input
              variant="plain"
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
    display: grid;
    gap: 0.625rem;
    min-width: 0;
  }
  /* One choice among the people with access: a full-width list of equal
     rows. The picked person carries the titanium edge of the passphrase field. */
  .account-list {
    display: grid;
    min-width: 0;
    border: 1px solid var(--setup-dim);
    background: var(--setup-canvas);
  }
  .account-list :global(.account-row) {
    min-height: 3.5rem;
    border-inline-start: 2px solid transparent;
    color: var(--setup-ink);
    cursor: pointer;
    transition: background-color 120ms;
  }
  .account-list :global(.account-row + .account-row) {
    border-top: 1px solid var(--setup-rule);
  }
  .account-list :global(.account-row:hover:not(.blocked)) {
    background: var(--setup-action);
  }
  .account-list :global(.account-row:has(input:checked)) {
    border-inline-start-color: var(--primary);
    background: var(--setup-action);
  }
  .account-list :global(.account-row.blocked) {
    cursor: not-allowed;
    color: var(--setup-quiet);
  }
  .account-initial {
    display: grid;
    place-items: center;
    width: 2.25rem;
    height: 2.25rem;
    background: var(--setup-action);
    color: var(--setup-ink);
    font-weight: 600;
    clip-path: polygon(0 0, calc(100% - 6px) 0, 100% 6px, 100% 100%, 0 100%);
  }
  :global(.account-row:has(input:checked)) .account-initial {
    background: var(--setup-ink);
    color: var(--setup-canvas);
  }
  :global(.account-row.blocked) .account-initial {
    opacity: 0.5;
  }
  .account-text {
    display: grid;
    gap: 0.1rem;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .account-text .account-role {
    font: 500 0.625rem/1.4 var(--font-mono);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .share-hint {
    max-width: 62ch;
    line-height: 1.45;
  }
  /* Adding a person is the secondary action: quieter and smaller than a row. */
  .guided-accounts :global(.add-person) {
    display: inline-flex;
    align-items: center;
    gap: 0.625rem;
    justify-self: start;
    min-height: 2.75rem;
    padding-inline: 0.75rem 1rem;
    border: 1px dashed var(--setup-dim);
    color: var(--setup-quiet);
    font-size: 0.875rem;
    transition:
      border-color 120ms,
      color 120ms;
  }
  .guided-accounts :global(.add-person:enabled:hover) {
    border-style: solid;
    border-color: var(--setup-quiet);
    color: var(--setup-ink);
  }
  .guided-accounts :global(.add-person:focus-visible) {
    outline: 2px solid var(--setup-signal);
    outline-offset: 2px;
  }
  .guided-accounts :global(.add-person:disabled) {
    cursor: not-allowed;
    opacity: 0.55;
  }
  .add-account {
    display: grid;
    gap: 0.375rem;
    min-width: 0;
  }
  .add-account :global(label) {
    color: var(--setup-quiet);
    font-size: 0.8125rem;
  }
  .add-row {
    display: flex;
    align-items: stretch;
    gap: 0.5rem;
    min-width: 0;
  }
  .add-row :global(input) {
    flex: 1;
    min-width: 0;
    min-height: 2.75rem;
    padding-inline: 0.875rem;
    border: 1px solid var(--setup-dim);
    background: var(--setup-canvas);
    color: var(--setup-ink);
  }
  .add-row :global(input:focus-visible) {
    outline: 2px solid var(--setup-signal);
    outline-offset: -1px;
  }
  .add-row :global(.add-submit) {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    min-height: 2.75rem;
    padding-inline: 1.25rem;
  }
  .add-row :global(.add-cancel) {
    display: grid;
    place-items: center;
    flex: none;
    width: 2.75rem;
    border: 1px solid var(--setup-dim);
    background: var(--setup-canvas);
    color: var(--setup-quiet);
    transition:
      border-color 120ms ease,
      color 120ms ease;
  }
  .add-row :global(.add-cancel:hover:enabled) {
    border-color: var(--setup-ink);
    color: var(--setup-ink);
  }
  .add-row :global(.add-cancel:focus-visible) {
    outline: 2px solid var(--setup-signal);
    outline-offset: -2px;
  }
  .guided-accounts :global(.account-retry) {
    justify-self: start;
  }
  .guided-accounts small,
  .guided-accounts p {
    font-size: 0.875rem;
    color: var(--setup-quiet);
  }
</style>
