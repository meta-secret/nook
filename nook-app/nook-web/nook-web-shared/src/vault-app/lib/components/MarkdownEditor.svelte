<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { Textarea } from '$lib/components/ui/textarea'
  import { markdownRenderer } from '$lib/content/markdown'
  import MarkdownBody from './MarkdownBody.svelte'
  import { MarkdownEditorTab } from './markdown-editor-state'

  let {
    value = $bindable(''),
    placeholder = '',
    testId = 'secret-value',
    minHeight = 'min-h-[24rem]',
    fill = false,
  }: {
    value?: string
    placeholder?: string
    testId?: string
    minHeight?: string
    /** Grow to fill the parent flex container instead of using a fixed min-height. */
    fill?: boolean
  } = $props()

  let tab = $state(MarkdownEditorTab.Write)

  const previewHtml = $derived(markdownRenderer.renderMarkdown(value))

  function adjustHeight(node: HTMLTextAreaElement): void {
    if (fill) return
    node.style.height = 'auto'
    node.style.height = `${node.scrollHeight}px`
  }
</script>

<div
  class="min-w-0 max-w-full overflow-hidden rounded-md border border-border bg-background {fill
    ? 'flex min-h-0 flex-1 flex-col sm:h-full'
    : ''}"
  data-testid="markdown-editor"
>
  <div
    class="flex shrink-0 items-center gap-1 border-b border-border bg-muted/25 px-2 py-1.5"
    role="tablist"
    aria-label="Markdown editor"
  >
    <Button
      variant="plain"
      type="button"
      role="tab"
      aria-selected={tab === MarkdownEditorTab.Write}
      data-testid="markdown-tab-write"
      class="rounded-md px-3 py-1 text-xs font-medium transition-colors {tab ===
      MarkdownEditorTab.Write
        ? 'bg-background text-foreground shadow-xs ring-1 ring-border/60'
        : 'text-muted-foreground hover:text-foreground'}"
      onclick={() => (tab = MarkdownEditorTab.Write)}
    >
      Edit
    </Button>
    <Button
      variant="plain"
      type="button"
      role="tab"
      aria-selected={tab === MarkdownEditorTab.Preview}
      data-testid="markdown-tab-preview"
      class="rounded-md px-3 py-1 text-xs font-medium transition-colors {tab ===
      MarkdownEditorTab.Preview
        ? 'bg-background text-foreground shadow-xs ring-1 ring-border/60'
        : 'text-muted-foreground hover:text-foreground'}"
      onclick={() => (tab = MarkdownEditorTab.Preview)}
    >
      Preview
    </Button>
  </div>

  <div
    class={fill ? 'flex min-h-0 flex-1 flex-col' : `${minHeight} flex flex-col`}
  >
    {#if tab === MarkdownEditorTab.Write}
      <Textarea
        variant="plain"
        {@attach adjustHeight}
        id="secure-note-body"
        data-testid={testId}
        bind:value
        {placeholder}
        oninput={(event) => adjustHeight(event.currentTarget)}
        class="block w-full border-0 bg-transparent px-3 py-2 font-sans text-sm leading-normal focus:outline-hidden focus:ring-0 {fill
          ? 'min-h-0 flex-1 resize-none'
          : `${minHeight} resize-none`}"
      />
    {:else}
      <div
        role="tabpanel"
        class="px-3 py-2 {fill
          ? 'min-h-0 flex-1 overflow-y-auto'
          : `${minHeight} overflow-y-auto`}"
      >
        {#if value.trim()}
          <MarkdownBody html={previewHtml} testId="markdown-preview" />
        {:else}
          <p class="text-sm text-muted-foreground">Nothing to preview</p>
        {/if}
      </div>
    {/if}
  </div>
</div>
