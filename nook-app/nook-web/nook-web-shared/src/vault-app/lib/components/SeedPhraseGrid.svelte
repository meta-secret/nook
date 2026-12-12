<script lang="ts">
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
  type PastedMnemonicApplication = {
    readonly text: string
    readonly startIndex: number
  }

  type SeedPhraseCellChange = {
    readonly index: number
    readonly nextValue: string
  }

  type SeedPhraseCellInput = {
    readonly index: number
    readonly nextValue: string
  }

  type SeedPhraseCellPaste = {
    readonly index: number
    readonly event: ClipboardEvent
  }

  type SeedPhraseSuggestionSelection = {
    readonly word: string
    readonly index: number
  }

  type SeedPhraseCellKeydown = {
    readonly index: number
    readonly event: KeyboardEvent
  }

  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import { Check } from '@lucide/svelte'
  import { Button } from '$lib/components/ui/button'
  import { Input, type InputEditEvent, InputOwnership } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    ChecksumStatusKind,
    FocusedWordKind,
    type ChecksumStatus,
    type FocusedWord,
  } from './seed-phrase-grid-state'
  import {
    infer_bip39_mnemonic_length,
    is_bip39_word_sequence_valid,
    is_known_bip39_word,
    join_bip39_words,
    NookBip39MnemonicLength,
    parse_bip39_words,
    suggest_bip39_words,
    validate_bip39_mnemonic,
  } from '$app-wasm'

  type MnemonicLength = 12 | 24

  let {
    vault,
    value = $bindable(''),
    valid: validity = $bindable(false),
    readonly = false,
    revealed = true,
  }: {
    vault: VaultState
    value?: string
    valid?: boolean
    readonly?: boolean
    revealed?: boolean
  } = $props()

  $effect(() => {
    void validity
  })

  let wordCount = $state<MnemonicLength>(12)
  const fromArgs: Parameters<typeof Array.from>[0] = { length: 24 }
  let cells = $state<string[]>(Array.from(fromArgs, () => ''))
  let syncingFromCells = $state(false)
  let focusedIndex = $state<FocusedWord>({ kind: FocusedWordKind.None })
  let suggestionIndex = $state(0)
  const inputRefs = Array.from(fromArgs, () => new FormControlFocus<HTMLInputElement>())
  let checksumValid = $state<ChecksumStatus>({
    kind: ChecksumStatusKind.NotChecked,
  })

  const gridCols = $derived(wordCount === 12 ? 'grid-cols-3' : 'grid-cols-4')
  const activeCells = $derived(cells.slice(0, wordCount))
  const perWordValid = $derived(is_bip39_word_sequence_valid(value, wordCount))
  const allWordsFilled = $derived(
    activeCells.every((word) => word.trim().length > 0),
  )
  const hasPhraseContent = $derived(
    activeCells.some((word) => word.trim().length > 0) ||
      value.trim().length > 0,
  )

  const suggestions = $derived.by(() => {
    if (readonly || focusedIndex.kind !== FocusedWordKind.Focused) return []
    const prefix = ((v) => (v ? v : ''))(
      cells[focusedIndex.index]?.trim().toLowerCase(),
    )
    if (!prefix || prefix.includes(' ')) return []
    if (is_known_bip39_word(prefix)) return []
    return suggest_bip39_words(prefix, 8)
  })

  function applyValueToCells(seed: string) {
    const inferred = infer_bip39_mnemonic_length(seed)
    if (inferred === NookBip39MnemonicLength.Words12) wordCount = 12
    if (inferred === NookBip39MnemonicLength.Words24) wordCount = 24

    const words = parse_bip39_words(seed)
    const fromArgs2: Parameters<typeof Array.from>[0] = { length: 24 }
    const next = Array.from(fromArgs2, () => '')
    for (let index = 0; index < words.length && index < 24; index += 1) {
      next[index] = ((v) => (v ? v : ''))(words[index])
    }
    cells = next
  }

  function syncValueFromCells() {
    syncingFromCells = true
    value = join_bip39_words(cells.slice(0, wordCount))
    queueMicrotask(() => {
      syncingFromCells = false
    })
  }

  function applyPastedMnemonic({
    text,
    startIndex,
  }: PastedMnemonicApplication) {
    const words = parse_bip39_words(text)
    if (words.length === 0) return

    if (words.length === 24) {
      wordCount = 24
    } else if (words.length > 12) {
      wordCount = 24
    } else {
      wordCount = 12
    }

    const next = [...cells]
    for (let offset = 0; offset < words.length; offset += 1) {
      const targetIndex = startIndex + offset
      if (targetIndex >= wordCount) break
      next[targetIndex] = ((v) => (v ? v : ''))(words[offset])
    }
    cells = next
    syncValueFromCells()
    focusedIndex = { kind: FocusedWordKind.None }
    focusCell(Math.min(startIndex + words.length, wordCount - 1))
  }

  function setWordCount(count: MnemonicLength) {
    if (readonly) return
    wordCount = count
    syncValueFromCells()
  }

  function clearPhrase() {
    if (readonly) return
    const fromArgs3: Parameters<typeof Array.from>[0] = { length: 24 }
    cells = Array.from(fromArgs3, () => '')
    wordCount = 12
    value = ''
    checksumValid = { kind: ChecksumStatusKind.NotChecked }
    focusedIndex = { kind: FocusedWordKind.None }
    suggestionIndex = 0
    focusCell(0)
  }

  function setCellValue({ index, nextValue }: SeedPhraseCellChange) {
    const next = [...cells]
    next[index] = nextValue.toLowerCase()
    cells = next
    syncValueFromCells()
  }

  function onCellInput({ index, nextValue }: SeedPhraseCellInput) {
    if (/\s/.test(nextValue)) {
      const applyPastedMnemonicArgs: Parameters<typeof applyPastedMnemonic>[0] =
        { text: nextValue, startIndex: index }
      applyPastedMnemonic(applyPastedMnemonicArgs)
      return
    }

    const setCellValueArgs: Parameters<typeof setCellValue>[0] = {
      index,
      nextValue,
    }
    setCellValue(setCellValueArgs)
    suggestionIndex = 0
  }

  function onCellPaste({ index, event }: SeedPhraseCellPaste) {
    if (readonly) return
    const text = event.clipboardData?.getData('text')
    if (!text?.trim()) return
    event.preventDefault()
    const applyPastedMnemonicArgs2: Parameters<typeof applyPastedMnemonic>[0] =
      { text, startIndex: index }
    applyPastedMnemonic(applyPastedMnemonicArgs2)
  }

  function selectSuggestion({ word, index }: SeedPhraseSuggestionSelection) {
    const setCellValueArgs2: Parameters<typeof setCellValue>[0] = {
      index,
      nextValue: word,
    }
    setCellValue(setCellValueArgs2)
    focusedIndex = { kind: FocusedWordKind.None }
    suggestionIndex = 0
    focusCell(index + 1)
  }

  function focusCell(index: number) {
    if (index < 0 || index >= wordCount) return
    queueMicrotask(() => {
      inputRefs[index]?.focus()
    })
  }

  function onCellKeyDown({ index, event }: SeedPhraseCellKeydown) {
    if (
      suggestions.length > 0 &&
      focusedIndex.kind === FocusedWordKind.Focused &&
      focusedIndex.index === index
    ) {
      if (event.key === 'ArrowDown') {
        event.preventDefault()
        suggestionIndex = Math.min(suggestionIndex + 1, suggestions.length - 1)
        return
      }
      if (event.key === 'ArrowUp') {
        event.preventDefault()
        suggestionIndex = Math.max(suggestionIndex - 1, 0)
        return
      }
      if (event.key === 'Enter') {
        event.preventDefault()
        const [firstSuggestion] = suggestions
        const word = suggestions[suggestionIndex] || firstSuggestion
        if (!word) return
        const selectSuggestionArgs: Parameters<typeof selectSuggestion>[0] = {
          word,
          index,
        }
        selectSuggestion(selectSuggestionArgs)
        return
      }
      if (event.key === 'Tab' && !event.shiftKey) {
        event.preventDefault()
        const [firstSuggestion] = suggestions
        const word = suggestions[suggestionIndex] || firstSuggestion
        if (!word) return
        const selectSuggestionArgs2: Parameters<typeof selectSuggestion>[0] = {
          word,
          index,
        }
        selectSuggestion(selectSuggestionArgs2)
        return
      }
    }

    if (event.key === 'Escape') {
      focusedIndex = { kind: FocusedWordKind.None }
      suggestionIndex = 0
    }
  }

  function cellInvalid(index: number): boolean {
    const word = cells[index]?.trim()
    if (!word) return false
    return !is_known_bip39_word(word)
  }

  $effect(() => {
    if (syncingFromCells) return
    applyValueToCells(value)
  })

  $effect(() => {
    if (readonly || !perWordValid || !allWordsFilled) {
      checksumValid = { kind: ChecksumStatusKind.NotChecked }
      validity = false
      return
    }

    const mnemonic = value
    const ok = validate_bip39_mnemonic(mnemonic)
    checksumValid = { kind: ChecksumStatusKind.Checked, valid: ok }
    validity = ok
  })
</script>

<div class="space-y-3" data-testid="seed-phrase-grid">
  {#if !readonly}
    <div class="flex flex-wrap items-center gap-2">
      <Button
        variant="chip"
        type="button"
        aria-pressed={wordCount === 12}
        data-testid="seed-word-count-12"
        onclick={() => setWordCount(12)}
      >
        {vault.t(I18N_KEYS.AddSecretSeedWordCount12)}
      </Button>
      <Button
        variant="chip"
        type="button"
        aria-pressed={wordCount === 24}
        data-testid="seed-word-count-24"
        onclick={() => setWordCount(24)}
      >
        {vault.t(I18N_KEYS.AddSecretSeedWordCount24)}
      </Button>
      <Button
        variant="chip"
        type="button"
        class="ml-auto disabled:pointer-events-none disabled:opacity-40"
        data-testid="seed-phrase-clear-btn"
        disabled={!hasPhraseContent}
        onclick={clearPhrase}
      >
        {vault.t(I18N_KEYS.AddSecretSeedPhraseClear)}
      </Button>
    </div>
  {/if}

  <div class="grid gap-2 {gridCols}">
    {#each activeCells as word, index (index)}
      <Label
        variant="plain"
        class="relative block"
        data-testid="seed-word-cell-{index + 1}"
      >
        <span
          class="pointer-events-none absolute left-2 top-1.5 z-10 font-mono text-[10px] font-medium tracking-wider text-muted-foreground"
        >
          {index + 1}
        </span>
        {#if readonly}
          <div
            class="flex h-11 items-center border border-border bg-muted/20 px-2 pt-3 font-mono text-xs text-foreground"
          >
            {#if revealed}
              <span class="truncate" data-testid="seed-word-{index + 1}"
                >{word}</span
              >
            {:else}
              <span aria-hidden="true" data-testid="seed-word-{index + 1}"
                >••••••</span
              >
            {/if}
          </div>
        {:else}
          <span class="relative block">
            <Input
              variant="plain"
              ownership={InputOwnership.Controlled}
              {@attach inputRefs[index]?.attach}
              type="text"
              value={word}
              autocomplete="off"
              spellcheck="false"
              inputmode="text"
              role="combobox"
              aria-autocomplete="list"
              aria-expanded={focusedIndex.kind === FocusedWordKind.Focused &&
                focusedIndex.index === index &&
                suggestions.length > 0}
              {...focusedIndex.kind === FocusedWordKind.Focused &&
              focusedIndex.index === index &&
              suggestions.length > 0
                ? { 'aria-controls': `seed-word-suggestions-${index + 1}` }
                : {}}
              data-testid="seed-word-{index + 1}"
              aria-invalid={cellInvalid(index)}
              {...cellInvalid(index)
                ? { 'aria-describedby': `seed-word-error-${index + 1}` }
                : {}}
              class="flex h-11 w-full rounded-none border bg-card px-2 pt-3 font-mono text-xs focus:border-foreground/40 focus:outline-hidden focus:ring-2 focus:ring-ring {cellInvalid(
                index,
              )
                ? 'border-destructive focus:ring-destructive/40'
                : 'border-border/45'}"
              oninput={(event: InputEditEvent) =>
                (() => {
                  const onCellInputArgs: Parameters<typeof onCellInput>[0] = {
                    index,
                    nextValue: event.currentTarget.value,
                  }
                  return onCellInput(onCellInputArgs)
                })()}
              onpaste={(event: ClipboardEvent) =>
                (() => {
                  const onCellPasteArgs: Parameters<typeof onCellPaste>[0] = {
                    index,
                    event,
                  }
                  return onCellPaste(onCellPasteArgs)
                })()}
              onfocus={() => {
                focusedIndex = { kind: FocusedWordKind.Focused, index }
                suggestionIndex = 0
              }}
              onblur={() => {
                queueMicrotask(() => {
                  if (
                    document.activeElement?.closest(
                      '[data-testid^="seed-word-suggestion-"]',
                    )
                  ) {
                    return
                  }
                  if (
                    focusedIndex.kind === FocusedWordKind.Focused &&
                    focusedIndex.index === index
                  )
                    focusedIndex = { kind: FocusedWordKind.None }
                })
              }}
              onkeydown={(event: KeyboardEvent) =>
                (() => {
                  const onCellKeyDownArgs: Parameters<typeof onCellKeyDown>[0] =
                    {
                      index,
                      event,
                    }
                  return onCellKeyDown(onCellKeyDownArgs)
                })()}
            />
            {#if focusedIndex.kind === FocusedWordKind.Focused && focusedIndex.index === index && suggestions.length > 0}
              <ul
                id="seed-word-suggestions-{index + 1}"
                role="listbox"
                data-testid="seed-word-suggestions"
                class="absolute left-0 right-0 top-full z-30 mt-px max-h-48 overflow-y-auto border border-foreground/30 bg-popover py-1 shadow-lg"
              >
                {#each suggestions as suggestion, suggestionIdx (suggestion)}
                  <li role="presentation">
                    <Button
                      variant="plain"
                      type="button"
                      role="option"
                      aria-selected={suggestionIdx === suggestionIndex}
                      data-testid="seed-word-suggestion-{suggestion}"
                      class="block w-full px-2.5 py-1.5 text-left font-mono text-xs transition-colors {suggestionIdx ===
                      suggestionIndex
                        ? 'bg-accent text-accent-foreground'
                        : 'text-foreground hover:bg-accent/60'}"
                      onmousedown={(event: MouseEvent) => event.preventDefault()}
                      onclick={() =>
                        (() => {
                          const selectSuggestionArgs3: Parameters<
                            typeof selectSuggestion
                          >[0] = { word: suggestion, index }
                          return selectSuggestion(selectSuggestionArgs3)
                        })()}
                    >
                      {suggestion}
                    </Button>
                  </li>
                {/each}
              </ul>
            {/if}
          </span>
          {#if cellInvalid(index) && !(focusedIndex.kind === FocusedWordKind.Focused && focusedIndex.index === index && suggestions.length > 0)}
            <span
              id="seed-word-error-{index + 1}"
              class="mt-1 block text-[10px] text-destructive"
            >
              {vault.t(I18N_KEYS.AddSecretSeedWordInvalid)}
            </span>
          {/if}
        {/if}
      </Label>
    {/each}
  </div>

  {#if !readonly && perWordValid && allWordsFilled && checksumValid.kind === ChecksumStatusKind.Checked && checksumValid.valid}
    <p class="nk-tag nk-tag-success" data-testid="seed-phrase-valid">
      <Check class="size-3.5 shrink-0" aria-hidden="true" />
      {vault.t(I18N_KEYS.AddSecretSeedPhraseValid)}
    </p>
  {:else if !readonly && perWordValid && allWordsFilled && checksumValid.kind === ChecksumStatusKind.Checked && !checksumValid.valid}
    <p
      class="text-xs text-destructive"
      data-testid="seed-phrase-checksum-error"
    >
      {vault.t(I18N_KEYS.AddSecretSeedPhraseInvalid)}
    </p>
  {/if}
</div>
