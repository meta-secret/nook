<!--
One of the keyring's pages, opened from Manage on its card: one row with
Back, the keyring it belongs to and the page's name, then its content in
one sheet.
The authenticated workspace supplies navigation outside this sheet.
-->
<script lang="ts">
  import type { Snippet } from "svelte";
  import BackButton from "$lib/components/workspace/BackButton.svelte";

  let {
    keyringName,
    title,
    testId,
    backLabel,
    onBack,
    children,
    footer,
  }: {
    keyringName: string;
    title: string;
    testId: string;
    /** Where Back goes. */
    backLabel: string;
    onBack: () => void;
    children: Snippet;
    /** The status line under the sheet. */
    footer: Snippet;
  } = $props();
</script>

<section
  class="mx-auto grid w-full min-w-0 max-w-3xl grid-cols-1 gap-3 sm:gap-5"
  data-testid="keyring-page"
  data-page={testId}
>
  <header class="flex min-w-0 items-center gap-3 sm:gap-4">
    <BackButton label={backLabel} testId="keyring-page-back" {onBack} />
    <div class="grid min-w-0 gap-0.5">
      {#if keyringName}
        <p class="nk-eyebrow truncate">{keyringName}</p>
      {/if}
      <h1
        tabindex="-1"
        class="wrap-anywhere text-[clamp(1.25rem,3.5vw,2rem)] leading-tight font-semibold tracking-[-0.02em] text-foreground"
      >
        {title}
      </h1>
    </div>
  </header>

  <div class="nk-frame-sheet min-w-0 p-3 sm:p-5 lg:p-7">
    {@render children()}
  </div>

  {@render footer()}
</section>
