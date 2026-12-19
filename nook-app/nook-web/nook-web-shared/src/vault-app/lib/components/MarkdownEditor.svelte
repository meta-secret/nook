<script lang="ts">
  import type { VaultState } from '$lib/vault.svelte'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import { Textarea } from '$lib/components/ui/textarea'
  import { markdownRenderer } from '$lib/content/markdown'
  import MarkdownBody from './MarkdownBody.svelte'
  import { MarkdownEditorTab } from './markdown-editor-state'

  let {
    vault,
    value = $bindable(''),
    placeholder = '',
  }: {
    vault: VaultState
    value?: string
    placeholder?: string
  } = $props()

  let tab = $state(MarkdownEditorTab.Write)

  const previewHtml = $derived(markdownRenderer.renderMarkdown(value))

  const tabClass =
    'rounded-md px-3 py-1 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground aria-selected:bg-background aria-selected:text-foreground aria-selected:shadow-xs aria-selected:ring-1 aria-selected:ring-border/60'
</script>

<div
  class="flex min-h-0 min-w-0 max-w-full flex-1 flex-col overflow-hidden rounded-md border border-border bg-background sm:h-full"
  data-testid="markdown-editor"
>
  <div
    class="flex shrink-0 items-center gap-1 border-b border-border bg-muted/25 px-2 py-1.5"
    role="tablist"
    aria-label={vault.t(I18N_KEYS.AddSecretMarkdownEditor)}
  >
    <Button
      variant="plain"
      type="button"
      role="tab"
      aria-selected={tab === MarkdownEditorTab.Write}
      data-testid="markdown-tab-write"
      class={tabClass}
      onclick={() => (tab = MarkdownEditorTab.Write)}
    >
      {vault.t(I18N_KEYS.CommonEdit)}
    </Button>
    <Button
      variant="plain"
      type="button"
      role="tab"
      aria-selected={tab === MarkdownEditorTab.Preview}
      data-testid="markdown-tab-preview"
      class={tabClass}
      onclick={() => (tab = MarkdownEditorTab.Preview)}
    >
      {vault.t(I18N_KEYS.AddSecretNotePreview)}
    </Button>
  </div>

  <div class="flex min-h-0 flex-1 flex-col">
    {#if tab === MarkdownEditorTab.Write}
      <Textarea
        variant="plain"
        id="secure-note-body"
        data-testid="secret-value"
        bind:value
        {placeholder}
        class="block min-h-0 w-full flex-1 resize-none border-0 bg-transparent px-3 py-2 font-sans text-sm leading-normal focus:outline-hidden focus:ring-0"
      />
    {:else}
      <div role="tabpanel" class="min-h-0 flex-1 overflow-y-auto px-3 py-2">
        {#if value.trim()}
          <MarkdownBody html={previewHtml} testId="markdown-preview" />
        {:else}
          <p class="text-sm text-muted-foreground">{vault.t(I18N_KEYS.AddSecretNothingToPreview)}</p>
        {/if}
      </div>
    {/if}
  </div>
</div>
