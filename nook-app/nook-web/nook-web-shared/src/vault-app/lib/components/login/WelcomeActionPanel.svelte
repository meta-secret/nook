<script lang="ts">
  import SetupDockBack from './SetupDockBack.svelte'
  import SetupShell from './SetupShell.svelte'
  import { focusAfterRender } from './focus-after-render'
  import type { SetupDiagramTarget } from './setup-detail'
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
    target,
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
    /** The diagram's place this choice is about. */
    target: SetupDiagramTarget
    open: boolean
    disabled: boolean
    icon: Snippet
    children: Snippet
  } = $props()

  function enterPanel(panel: HTMLElement): void {
    const focusOptions: FocusOptions = { preventScroll: true }
    const scrollOptions: ScrollIntoViewOptions = { block: 'nearest' }
    panel.querySelector<HTMLElement>('.setup-heading')?.focus(focusOptions)
    panel.scrollIntoView?.(scrollOptions)
  }

  async function goBack(): Promise<void> {
    if (disabled) return
    open = false
    await focusAfterRender(launcher)
  }
</script>

{#if open}
  <div class="w-full min-w-0" {@attach enterPanel}>
    <SetupShell
      {vault}
      {target}
      welcome
      {id}
      testId={id}
      titleId={id + '-heading'}
      {title}
    >
      {#snippet back()}
        <SetupDockBack
          label={vault.t(I18N_KEYS.CommonBack)}
          testId={id + '-back'}
          {disabled}
          onBack={goBack}
        />
      {/snippet}
      <div class="grid gap-3">{@render children()}</div>
    </SetupShell>
  </div>
{:else}
  <Button
    variant="plain"
    id={launcher}
    data-testid={launcher}
    class="flex min-h-12 min-w-0 flex-auto items-center justify-center gap-1.5 rounded-[var(--button-radius-compact)] px-1.5 py-2 text-start text-[clamp(0.875rem,3.7vw,0.9375rem)] font-medium leading-tight text-balance hover:text-foreground focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring disabled:opacity-50"
    {disabled}
    onclick={() => {
      if (!disabled) open = true
    }}
  >
    <span class="shrink-0 text-muted-foreground">{@render icon()}</span>
    <span class="min-w-0 [overflow-wrap:anywhere]">{label}</span>
  </Button>
{/if}
