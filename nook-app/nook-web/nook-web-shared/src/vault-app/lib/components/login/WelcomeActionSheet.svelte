<script lang="ts">
  import { X } from '@lucide/svelte'
  import { Dialog } from 'bits-ui'
  import type { Snippet } from 'svelte'
  import { Button } from '$lib/components/ui/button'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    id,
    launcher,
    label,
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
    label: string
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
    class="flex min-h-24 w-full flex-col items-center justify-center gap-2 rounded-lg bg-card px-2 py-3 text-center text-base font-medium leading-tight text-balance hover:bg-accent focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring disabled:opacity-50"
    {disabled}
    onclick={() => {
      if (!disabled) open = true
    }}
  >
    <span class="text-[var(--success)]">{@render icon()}</span>
    <span>{label}</span>
  </Button>
  <Dialog.Portal>
    <Dialog.Overlay class="welcome-action-backdrop fixed inset-0 z-50 bg-black/45 backdrop-blur-sm" data-testid={id + '-backdrop'} />
    <Dialog.Content
      {id}
      data-testid={id}
      class="welcome-action-sheet fixed inset-x-0 bottom-0 z-50 mx-auto w-full overflow-y-auto overscroll-contain rounded-t-[10px] bg-card text-foreground shadow-2xl sm:inset-x-auto sm:bottom-auto sm:left-1/2 sm:top-1/2 sm:max-w-[26rem] sm:-translate-x-1/2 sm:-translate-y-1/2 sm:rounded-xl"
      onOpenAutoFocus={focusChoice}
      onCloseAutoFocus={restoreLauncher}
    >
      <div class="mb-3 flex min-h-11 items-center justify-between gap-2">
        <Dialog.Title class="text-xl font-semibold">{title}</Dialog.Title>
        <Dialog.Close
          aria-label={vault.t(I18N_KEYS.LoginNewVaultClose)}
          data-testid={id + '-close'}
          class="-me-2 grid size-11 shrink-0 place-items-center hover:bg-accent focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring"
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
    padding: 1rem calc(1.25rem + env(safe-area-inset-right))
      calc(1.5rem + env(safe-area-inset-bottom)) calc(1.25rem + env(safe-area-inset-left));
  }
  @media (prefers-reduced-motion: no-preference) {
    :global(.welcome-action-sheet),
    :global(.welcome-action-backdrop) {
      transition: opacity 160ms ease-out, transform 180ms ease-out;
    }
    @starting-style {
      :global(.welcome-action-sheet),
      :global(.welcome-action-backdrop) {
        opacity: 0;
      }
      :global(.welcome-action-sheet) {
        transform: translateY(10px);
      }
    }
  }
</style>
