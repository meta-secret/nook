<!-- A screen's heading: where it is, what it is for, and at most one short
line under it. -->
<script lang="ts">
  import { mobile } from './mobile-ui'

  let {
    eyebrow,
    title,
    sub = '',
  }: { eyebrow: string; title: string; sub?: string } = $props()
</script>

<header class="mb-6">
  <p class={mobile.eyebrow}>{eyebrow}</p>
  <h1 class={mobile.title}>{title}</h1>
  {#if sub}<p class={mobile.sub}>{sub}</p>{/if}
</header>
