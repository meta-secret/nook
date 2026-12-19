<script lang="ts">
  import type { Snippet } from 'svelte'
  import type { Attachment } from 'svelte/attachments'

  let {
    words,
    label,
    testId,
    attachCode,
    children,
  }: {
    words: string
    label: string
    testId: string
    attachCode?: Attachment<HTMLElement>
    children?: Snippet
  } = $props()
</script>

<div class="passphrase" role="group" aria-label={label}>
  <div class="block">
    <code
      data-testid={testId}
      translate="no"
      dir="ltr"
      {@attach attachCode}
    >{words}</code>
    {@render children?.()}
  </div>
</div>

<style>
  .passphrase {
    container: passphrase / inline-size;
    min-width: 0;
    width: 100%;
  }
  .block {
    display: flex;
    align-items: center;
    gap: 0.875rem;
    padding: 1rem;
    border: 1px solid var(--input);
    border-radius: var(--button-radius-compact, 0);
    background: var(--recess, var(--secondary));
    color: var(--foreground);
  }
  code {
    display: block;
    flex: 1;
    min-width: 0;
    font: 600 clamp(1rem, 4cqi, 1.125rem)/1.55 var(--font-mono);
    font-variant-ligatures: none;
    text-align: start;
    text-transform: none;
    white-space: pre-wrap;
    word-break: normal;
    overflow-wrap: anywhere;
  }
  @container passphrase (width < 26rem) {
    .block {
      flex-direction: column;
      align-items: stretch;
      padding: 0.875rem;
    }
  }
</style>
