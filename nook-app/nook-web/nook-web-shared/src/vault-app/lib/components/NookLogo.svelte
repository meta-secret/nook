<script lang="ts">
  import NookIcon from '$web-shared/components/NookIcon.svelte'
  import { ApplicationPath } from '$lib/runtime/routes'
  import { LogoSize } from './nook-logo-state'

  let {
    size = LogoSize.Small,
    alt = 'Nook',
    class: className = '',
  }: {
    size?: LogoSize
    alt?: string
    class?: string
  } = $props()

  const sizeClass = $derived(
    size === LogoSize.Large
      ? 'size-24'
      : size === LogoSize.Medium
        ? 'size-14'
        : 'size-10',
  )
</script>

<div
  class="nook-logo relative inline-flex shrink-0 items-center justify-center {sizeClass} {className}"
  data-testid="nook-logo"
>
  <NookIcon
    src={ApplicationPath.current.link('/nook-cipher-rotor.webp')}
    {alt}
    class="size-full object-contain"
  />
</div>
