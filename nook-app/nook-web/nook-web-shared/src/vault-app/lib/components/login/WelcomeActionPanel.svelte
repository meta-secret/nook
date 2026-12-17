<script lang="ts">
  import { ArrowLeft } from '@lucide/svelte'
  import { focusAfterRender } from './focus-after-render'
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
    icon: Snippet
    children: Snippet
  } = $props()

  function enterPanel(panel: HTMLElement): void {
    panel.querySelector('h2')?.focus({ preventScroll: true })
    panel.scrollIntoView?.({ block: 'nearest' })
  }

  async function goBack(): Promise<void> {
    if (disabled) return
    open = false
    await focusAfterRender(launcher)
  }
</script>

{#if open}
  <section
    {id}
    data-testid={id}
    aria-labelledby={id + '-heading'}
    class="grid w-full gap-3 scroll-my-4"
    {@attach enterPanel}
  >
    <div class="flex items-center gap-2">
      <h2 id={id + '-heading'} tabindex="-1" class="text-xl font-semibold leading-tight">
        {title}
      </h2>
      <Button
        variant="header-tool"
        class="order-first flex shrink-0"
        data-testid={id + '-back'}
        aria-label={vault.t(I18N_KEYS.CommonBack)}
        {disabled}
        onclick={goBack}
      >
        <ArrowLeft size={20} aria-hidden="true" />
      </Button>
    </div>
    {@render children()}
  </section>
{:else}
  <Button
    variant="plain"
    id={launcher}
    data-testid={launcher}
    class="flex min-h-24 w-full flex-col items-center justify-center gap-2 rounded-lg bg-card px-2 py-3 text-center text-base font-medium leading-tight text-balance hover:bg-accent focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring disabled:opacity-50"
    {disabled}
    onclick={() => {
      if (!disabled) open = true
    }}
  >
    <span class="text-[var(--success)]">{@render icon()}</span>
    <span>{label}</span>
  </Button>
{/if}
