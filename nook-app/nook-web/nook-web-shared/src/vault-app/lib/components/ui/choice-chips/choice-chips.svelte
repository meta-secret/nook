<!--
A short list of choices shown at once as square chips, one of them picked:
the visible replacement for a native dropdown. Arrow keys move the pick, as
in any radio group.
-->
<script lang="ts" generics="ChoiceValue extends string">
  import type { KeyboardEventHandler } from 'svelte/elements'
  import { Button } from '$lib/components/ui/button'
  import { ChoiceLayout, type ChoiceChip } from './choice-chip'

  const styles = {
    [ChoiceLayout.Chips]: {
      group: 'flex flex-wrap gap-1.5',
      button: 'inline-flex h-8 items-center border px-2.5 text-xs transition-colors disabled:opacity-50 aria-checked:border-foreground/70 aria-checked:bg-accent aria-checked:text-foreground border-border text-muted-foreground aria-[checked=false]:hover:border-foreground/40 aria-[checked=false]:hover:text-foreground',
    },
    [ChoiceLayout.Segmented]: {
      group: 'inline-flex shrink-0 self-start border border-border sm:self-center',
      button: 'px-4 py-2 text-sm font-medium transition-colors disabled:opacity-50 aria-checked:bg-foreground aria-checked:text-background text-muted-foreground aria-[checked=false]:hover:bg-accent aria-[checked=false]:hover:text-foreground',
    },
  }

  let {
    layout = ChoiceLayout.Chips,
    label,
    choices,
    value,
    disabled,
    testid,
    onpick,
  }: {
    layout?: ChoiceLayout
    /** What the group chooses, for screen readers. */
    label: string
    choices: readonly ChoiceChip<ChoiceValue>[]
    value: ChoiceValue
    disabled: boolean
    /** The group's test id; each chip adds `-<value>`. */
    testid: string
    onpick: (value: ChoiceValue) => void
  } = $props()

  const step: KeyboardEventHandler<HTMLDivElement> = (event) => {
    let moved: number
    switch (event.key) {
      case 'ArrowRight':
      case 'ArrowDown':
        moved = 1
        break
      case 'ArrowLeft':
      case 'ArrowUp':
        moved = choices.length - 1
        break
      default:
        return
    }
    event.preventDefault()
    const at = choices.findIndex((choice) => choice.value === value)
    const next = (at + moved) % choices.length
    for (const [index, choice] of choices.entries()) {
      if (index === next) onpick(choice.value)
    }
    event.currentTarget.querySelectorAll('button')[next]?.focus()
  }
</script>

<div
  class={styles[layout].group}
  role="radiogroup"
  aria-label={label}
  data-testid={testid}
  tabindex="-1"
  {...!disabled && { onkeydown: step }}
>
  {#each choices as choice (choice.value)}
    {@const picked = choice.value === value}
    <Button
      variant="plain"
      role="radio"
      aria-checked={picked}
      tabindex={picked ? 0 : -1}
      class={styles[layout].button}
      data-testid="{testid}-{choice.value}"
      {disabled}
      onclick={() => onpick(choice.value)}
    >
      {choice.label}
    </Button>
  {/each}
</div>
