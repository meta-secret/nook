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
    class="flex min-h-12 min-w-0 flex-auto items-center justify-center gap-1.5 rounded-[var(--button-radius-compact)] px-1.5 py-2 text-start text-[clamp(0.875rem,3.7vw,0.9375rem)] font-medium leading-tight text-balance hover:bg-accent/50 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring disabled:opacity-50"
    {disabled}
    onclick={() => {
      if (!disabled) open = true
    }}
  >
    <span class="shrink-0 text-[var(--success)]">{@render icon()}</span>
    <span class="min-w-0 [overflow-wrap:anywhere]">{label}</span>
  </Button>
{/if}
