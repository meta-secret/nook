<script lang="ts">
  import { tick } from 'svelte'
  import { supported_app_locales, type NookAppLocale } from '$app-wasm'

  const LOCALES = supported_app_locales()

  let {
    locale,
    label,
    quiet = false,
    onselect,
  }: {
    locale: NookAppLocale
    label: string
    quiet?: boolean
    onselect: (value: NookAppLocale) => boolean | Promise<boolean>
  } = $props()

  const selected = $derived(LOCALES.find((option) => option.value === locale))
  let open = $state(false)
  let root: HTMLDivElement
  let trigger: HTMLButtonElement

  async function showOptions() {
    open = true
    await tick()
    root.querySelector<HTMLButtonElement>('[aria-selected="true"]')?.focus()
  }

  function dismiss() {
    open = false
    trigger.focus()
  }

  async function selectLocale(value: NookAppLocale) {
    if ((await onselect(value)) && open) dismiss()
  }

  function navigateOptions(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault()
      event.stopPropagation()
      dismiss()
      return
    }
    const options = Array.from(
      root.querySelectorAll<HTMLButtonElement>('[role="option"]'),
    )
    const index = options.findIndex((option) => option === event.currentTarget)
    let next: number
    switch (event.key) {
      case 'ArrowDown':
        next = (index + 1) % options.length
        break
      case 'ArrowUp':
        next = (index + options.length - 1) % options.length
        break
      case 'Home':
        next = 0
        break
      case 'End':
        next = options.length - 1
        break
      default:
        return
    }
    event.preventDefault()
    options[next]?.focus()
  }

  function handleDocumentClick(event: MouseEvent) {
    if (!open) return
    const target = event.target
    if (target instanceof Node && !root.contains(target)) open = false
  }

  $effect(() => {
    if (!open) return
    document.addEventListener('click', handleDocumentClick)
    return () => {
      document.removeEventListener('click', handleDocumentClick)
    }
  })
</script>

<div
  bind:this={root}
  class="relative"
  onfocusout={(event) => {
    if (
      event.relatedTarget instanceof Node &&
      !root.contains(event.relatedTarget)
    )
      open = false
  }}
>
  <button
    type="button"
    aria-label={label}
    bind:this={trigger}
    aria-haspopup="listbox"
    aria-expanded={open}
    data-testid="header-language-select"
    class="inline-flex items-center justify-center text-xs font-bold text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring {quiet
      ? 'size-11 rounded-md'
      : 'nk-cut-foot size-10 rounded-lg border border-border/40 bg-background/60 sm:bg-background/70'}"
    onclick={() => {
      if (open) dismiss()
      else void showOptions()
    }}
    onkeydown={(event) => {
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        event.preventDefault()
        void showOptions()
      }
    }}
  >
    {selected?.displayCode}
  </button>

  {#if open}
    <ul
      role="listbox"
      aria-label={label}
      class="absolute right-0 top-full z-50 mt-1.5 min-w-[6.75rem] overflow-hidden rounded-lg border border-border/60 bg-popover p-1 shadow-md"
    >
      {#each LOCALES as option (option.value)}
        <li role="presentation">
          <button
            type="button"
            role="option"
            tabindex="-1"
            onkeydown={navigateOptions}
            aria-selected={locale === option.value}
            data-testid="header-language-option-{option.value}"
            class="flex w-full items-center rounded-md px-3 py-1.5 text-left text-xs font-medium transition-colors {locale ===
            option.value
              ? 'bg-accent text-foreground'
              : 'text-muted-foreground hover:bg-accent/60 hover:text-foreground'}"
            onclick={() => selectLocale(option.value)}
          >
            {option.label}
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</div>
