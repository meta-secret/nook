<script lang="ts">
  import { ChevronRight, X } from '@lucide/svelte'
  import { Dialog } from 'bits-ui'
  import type { Snippet } from 'svelte'
  import { Button } from '$lib/components/ui/button'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    id,
    launcher,
    title,
    open = $bindable(false),
    disabled,
    initialFocus,
    icon,
    children,
  }: {
    vault: VaultState
    id: string
    launcher: string
    title: string
    open: boolean
    disabled: boolean
    initialFocus: string
    icon: Snippet
    children: Snippet
  } = $props()

  function focusChoice(event: Event): void {
    event.preventDefault()
    const panel = document.getElementById(id)
    if (panel && (document.activeElement === panel || !panel.contains(document.activeElement))) {
      document.getElementById(initialFocus)?.focus()
    }
  }

  function restoreLauncher(event: Event): void {
    event.preventDefault()
    // Navigating to a route destroys the open sheet. Its destination owns focus.
    if (!open && !disabled) document.getElementById(launcher)?.focus()
  }
</script>

<Dialog.Root bind:open>
  <Button
    variant="plain"
    id={launcher}
    data-testid={launcher}
    aria-haspopup="dialog"
    class="flex min-h-[3.25rem] w-full items-center gap-3 px-4 py-2 text-start text-base font-medium hover:bg-accent focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring disabled:opacity-50"
    {disabled}
    onclick={() => {
      if (!disabled) open = true
    }}
  >
    {@render icon()}
    <span>{title}</span>
    <ChevronRight class="ms-auto size-4 shrink-0" aria-hidden="true" />
  </Button>
  <Dialog.Portal>
    <Dialog.Overlay class="fixed inset-0 z-50 bg-black/60" data-testid={id + '-backdrop'} />
    <Dialog.Content
      {id}
      data-testid={id}
      class="welcome-action-sheet fixed inset-x-0 bottom-0 z-50 mx-auto w-full overflow-y-auto overscroll-contain border-t border-border bg-background text-foreground shadow-xl sm:inset-x-auto sm:bottom-auto sm:left-1/2 sm:top-1/2 sm:max-w-[26rem] sm:-translate-x-1/2 sm:-translate-y-1/2 sm:border"
      onOpenAutoFocus={focusChoice}
      onCloseAutoFocus={restoreLauncher}
    >
      <div class="flex min-h-14 items-center justify-between gap-2 ps-4 pe-1">
        <Dialog.Title class="text-lg font-semibold">{title}</Dialog.Title>
        <Dialog.Close
          aria-label={vault.t(I18N_KEYS.LoginNewVaultClose)}
          data-testid={id + '-close'}
          class="grid size-11 shrink-0 place-items-center hover:bg-accent focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring"
        >
          <X size={20} aria-hidden="true" />
        </Dialog.Close>
      </div>
      {@render children()}
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>

<style>
  :global(.welcome-action-sheet) {
    max-height: calc(100dvh - env(safe-area-inset-top) - 1rem);
    padding-bottom: env(safe-area-inset-bottom);
    padding-inline: env(safe-area-inset-left) env(safe-area-inset-right);
  }
</style>
