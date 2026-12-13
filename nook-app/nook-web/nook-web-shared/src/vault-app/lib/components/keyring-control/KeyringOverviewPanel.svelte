<!--
The current keyring's overview, opened beside its card on the hub: actions
first, details after. The same panel serves a keyring with a vault open
and one unlocked without any.
-->
<script lang="ts">
  import { Input } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { Pencil, X } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { NookKeyringHealth } from '$app-wasm'
  import type { VaultState } from '$lib/vault.svelte'
  import type { WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import { Button } from '$lib/components/ui/button'
  import type { KeyringRename } from '$lib/vault/keyring-control.svelte'
  import { KeyringStandingPresentation } from './keyring-standing'
  import KeyringPanel from './KeyringPanel.svelte'

  let {
    vault,
    health,
    onOpen,
    onAddSyncProvider,
    onSetupCloud,
    onClose,
  }: {
    vault: VaultState
    health: NookKeyringHealth
    onOpen: (section: WorkspaceSection) => void
    onAddSyncProvider: () => void
    onSetupCloud?: () => void
    onClose: () => void
  } = $props()

  const control = $derived(vault.keyringControl)
  const snapshot = $derived(control.snapshot)
  const canRename = $derived(
    new KeyringStandingPresentation(snapshot).isMember(),
  )
  let editingId = $state('')
  let draft = $state('')
  let renameError = $state('')
  const editing = $derived(
    snapshot !== false && editingId === snapshot.keyringId,
  )

  function beginRename(): void {
    if (snapshot === false) return
    editingId = snapshot.keyringId
    draft = snapshot.keyringLabel
    renameError = ''
  }

  async function saveRename(event: SubmitEvent): Promise<void> {
    event.preventDefault()
    if (!editing || control.busy) return
    renameError = ''
    const request: KeyringRename = { keyringId: editingId, label: draft }
    const renamed = await control.renameKeyring(request)
    if (renamed.isOk()) editingId = ''
    else renameError = vault.t(renamed.error.translationKey)
  }
</script>

<div class="grid gap-4">
  <header class="flex items-center justify-between gap-3">
    <!-- The keyring's own name leads; renaming it is a small edit beside it. -->
    <div class="flex min-w-0 items-center gap-1.5">
      <h2
        class="min-w-0 truncate text-lg font-semibold tracking-tight text-foreground"
        data-testid="keyring-overview-title"
      >
        {snapshot !== false && snapshot.keyringLabel.trim()
          ? snapshot.keyringLabel.trim()
          : vault.t(I18N_KEYS.IdentityOverviewEyebrow)}
      </h2>
      {#if canRename && !editing}
        <Button
          variant="icon-action"
          class="flex-none"
          disabled={control.busy}
          aria-label={vault.t(I18N_KEYS.IdentityControlRenameKeyring)}
          title={vault.t(I18N_KEYS.IdentityControlRenameKeyring)}
          data-testid="keyring-overview-rename"
          onclick={beginRename}
        >
          <Pencil class="size-3.5" aria-hidden="true" />
        </Button>
      {/if}
    </div>
    <div class="flex flex-none items-center gap-2">
      <Button
        variant="icon-action"
        aria-label={vault.t(I18N_KEYS.IdentityOverviewClosePanel)}
        title={vault.t(I18N_KEYS.IdentityOverviewClosePanel)}
        data-testid="keyring-overview-close"
        onclick={onClose}
      >
        <X class="size-4" aria-hidden="true" />
      </Button>
    </div>
  </header>
  {#if canRename && editing}
    <form class="grid gap-2" onsubmit={saveRename}>
      <Label variant="plain" for="keyring-rename-input" class="text-sm font-medium">
        {vault.t(I18N_KEYS.NewIdentityNameLabel)}
      </Label>
      <p id="keyring-rename-visibility" class="text-xs text-muted-foreground">
        {vault.t(I18N_KEYS.FirstRunNameBody)}
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <Input
          variant="plain"
          id="keyring-rename-input"
          type="text"
          required
          maxlength={64}
          autocomplete="off"
          aria-describedby="keyring-rename-visibility"
          disabled={control.busy}
          class="h-9 min-w-0 flex-1 border border-border bg-card px-3 text-sm focus-visible:outline-2 focus-visible:outline-ring"
          bind:value={draft}
          data-testid="keyring-rename-input"
        />
        <Button
          type="submit"
          size="sm"
          disabled={control.busy}
          data-testid="keyring-rename-save"
        >
          {vault.t(I18N_KEYS.CommonSave)}
        </Button>
        <Button
          type="button"
          size="sm"
          variant="ghost"
          disabled={control.busy}
          data-testid="keyring-rename-cancel"
          onclick={() => (editingId = '')}
        >
          {vault.t(I18N_KEYS.CommonCancel)}
        </Button>
      </div>
      {#if renameError}
        <p class="text-xs text-destructive" role="alert">{renameError}</p>
      {/if}
    </form>
  {/if}
  <KeyringPanel
    {vault}
    {health}
    {onOpen}
    {onAddSyncProvider}
    {...onSetupCloud ? { onSetupCloud } : {}}
  />
</div>
