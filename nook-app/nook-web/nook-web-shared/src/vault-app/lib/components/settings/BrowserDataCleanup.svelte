<script lang="ts">
  import { Trash2, TriangleAlert } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'
  import { focusAfterRender } from '../login/focus-after-render'

  let { vault, picker = false }: { vault: VaultState; picker?: boolean } = $props()
  let confirming = $state(false)
  let attempted = $state(false)
  const triggerId = $props.id()
  const cancelId = triggerId + '-cancel'

  function open() {
    attempted = false
    confirming = true
    void focusAfterRender(cancelId)
  }

  function cancel() {
    confirming = false
    void focusAfterRender(triggerId)
  }

  async function confirmDeletion() {
    attempted = true
    await vault.deleteLocalBrowserData()
  }
</script>

{#if confirming && picker}
  <div
    class="grid w-full min-w-0 gap-3 px-1 py-2.5"
    data-testid="delete-local-vault-confirmation"
  >
    <p class="flex gap-2.5 text-sm leading-snug text-foreground">
      <TriangleAlert class="mt-0.5 size-4 shrink-0 text-destructive" aria-hidden="true" />
      <span>{vault.t(I18N_KEYS.SettingsDeleteLocalConfirm)}</span>
    </p>
    {#if attempted && vault.errorMsg}
      <p class="text-sm text-destructive" role="alert">{vault.errorMsg}</p>
    {/if}
    <div class="grid grid-cols-2 gap-2">
      <Button
        type="button"
        variant="outline"
        class="min-h-10 w-full"
        disabled={vault.isSaving}
        id={cancelId}
        data-testid="delete-local-vault-cancel"
        onclick={cancel}
      >
        {vault.t(I18N_KEYS.CommonCancel)}
      </Button>
      <Button
        type="button"
        variant="destructive"
        class="min-h-10 w-full whitespace-normal"
        disabled={vault.isSaving || vault.isInitializing}
        data-testid="delete-local-vault-confirm"
        onclick={confirmDeletion}
      >
        <Trash2 class="size-4 shrink-0" aria-hidden="true" />
        {vault.isSaving
          ? vault.t(I18N_KEYS.SettingsDeletingLocal)
          : vault.t(I18N_KEYS.SettingsDeleteLocalConfirmButton)}
      </Button>
    </div>
  </div>
{:else if confirming}
  <div
    class="nk-banner col-span-full grid w-full min-w-0 gap-3 border-l-destructive bg-destructive/5 p-4"
    data-testid="delete-local-vault-confirmation"
  >
    <p class="text-sm font-medium text-foreground">
      {vault.t(I18N_KEYS.SettingsDeleteLocalConfirm)}
    </p>
    {#if attempted && vault.errorMsg}
      <p class="text-sm text-destructive" role="alert">{vault.errorMsg}</p>
    {/if}
    <div class="flex flex-wrap gap-2">
      <Button
        type="button"
        variant="destructive"
        size="sm"
        disabled={vault.isSaving || vault.isInitializing}
        data-testid="delete-local-vault-confirm"
        onclick={confirmDeletion}
      >
        <Trash2 class="size-3.5" />
        {vault.isSaving
          ? vault.t(I18N_KEYS.SettingsDeletingLocal)
          : vault.t(I18N_KEYS.SettingsDeleteLocalConfirmButton)}
      </Button>
      <Button
        type="button"
        variant="outline"
        size="sm"
        disabled={vault.isSaving}
        id={cancelId}
        data-testid="delete-local-vault-cancel"
        onclick={cancel}
      >
        {vault.t(I18N_KEYS.CommonCancel)}
      </Button>
    </div>
  </div>
{:else}
  <Button
    type="button"
    variant={picker ? 'ghost' : 'outline'}
    size="sm"
    class="min-h-11 max-w-full justify-self-start text-destructive hover:bg-destructive/10 hover:text-destructive {picker ? 'h-auto w-full justify-start gap-2.5 rounded-md px-2.5 py-2 text-start whitespace-normal' : 'w-fit border-destructive/40'}"
    disabled={vault.isInitializing || vault.isSaving}
    id={triggerId}
    data-testid="delete-local-vault-button"
    onclick={open}
  >
    <Trash2 class="size-4 shrink-0" aria-hidden="true" />
    {vault.t(picker ? I18N_KEYS.SettingsCleanup : I18N_KEYS.SettingsDeleteLocalButton)}
  </Button>
{/if}
