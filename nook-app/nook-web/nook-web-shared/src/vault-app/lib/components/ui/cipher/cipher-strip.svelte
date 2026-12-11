<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { cn } from '$lib/utils'
  import { CipherIntro, CipherStripText } from './cipher-text'

  let {
    length = 48,
    class: className = '',
  }: {
    length?: number
    class?: string
  } = $props()

  const strip = new CipherStripText(untrack(() => length))
  let text = $state(strip.text)

  onMount(() => {
    const intro = new CipherIntro(160)
    return intro.play(() => {
      strip.tick(3)
      text = strip.text
    })
  })
</script>

<span class={cn('nk-cipher-strip', className)} aria-hidden="true">{text}</span>
