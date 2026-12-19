<!--
A page pushed over a phone tab: a dotted Back box and the page's title in
the header's place. The tab bar is gone until Back.
-->
<script lang="ts">
  import SetupDockBack from '../login/SetupDockBack.svelte'

  let {
    title,
    backLabel,
    onBack,
  }: {
    title: string
    /** Where Back goes, for screen readers and the tooltip. */
    backLabel: string
    onBack: () => void
  } = $props()
</script>

<header class="nk-phone-header gap-3" data-testid="mobile-page-header">
  <SetupDockBack label={backLabel} testId="mobile-page-back" {onBack} />
  <h1
    tabindex="-1"
    class="min-w-0 flex-1 truncate text-[1.0625rem] font-semibold tracking-[-0.01em] focus:outline-none"
    data-testid="mobile-page-title"
  >
    {title}
  </h1>
</header>
