<script lang="ts">
  import { I18N_KEYS, type I18nKey } from '../../../generated/i18n-keys'
  import type { NookImportResult } from '$lib/nook'
  import type { VaultState } from '$lib/vault.svelte'
  import type { TranslationRequest } from '$lib/vault/translation'

  let {
    vault,
    result,
    importedKey,
    skippedKey,
    testId,
  }: {
    vault: VaultState
    result: NookImportResult | false
    importedKey: I18nKey
    skippedKey: I18nKey
    testId: string
  } = $props()

  function reportLabels(report: NookImportResult) {
    const imported: TranslationRequest = {
      key: importedKey,
      replacements: { count: String(report.imported) },
    }
    const skipped: TranslationRequest = {
      key: skippedKey,
      replacements: {
        unsupported: String(report.skippedUnsupported),
        duplicates: String(report.skippedDuplicates),
      },
    }
    const passkeys: TranslationRequest = {
      key: I18N_KEYS.ImportFeedbackSkippedPasskeys,
      replacements: { count: String(report.skippedPasskeys) },
    }
    const reasons = report.passkeySkips.map((skip) => {
      const reason: TranslationRequest = {
        key: skip.translationKey,
        replacements: { count: String(skip.count), detail: skip.detail },
      }
      return vault.t(reason)
    })
    return {
      imported: vault.t(imported),
      skipped: vault.t(skipped),
      passkeys: report.skippedPasskeys > 0 ? vault.t(passkeys) : '',
      reasons,
    }
  }
</script>

<!-- Keep the live region mounted before the asynchronous result arrives. -->
<div role="status" aria-atomic="true" class:sr-only={!result}>
  {#if result}
    {@const labels = reportLabels(result)}
    <div
      class="space-y-1 rounded-lg border p-3 text-sm text-foreground {result.skippedUnsupported
        ? 'border-warning/40 bg-warning/10'
        : 'border-success/30 bg-success/10'}"
      data-testid={testId}
    >
      <p class="font-medium">{labels.imported}</p>
      <p class="text-xs text-muted-foreground">{labels.skipped}</p>
      {#if labels.passkeys}
        <p class="font-medium text-warning" data-testid="import-skipped-passkeys">
          {labels.passkeys}
        </p>
        {#if labels.reasons.length > 0}
          <ul class="list-disc space-y-0.5 pl-5 text-xs" data-testid="import-passkey-skip-reasons">
            {#each labels.reasons as reason (reason)}
              <li>{reason}</li>
            {/each}
          </ul>
        {/if}
      {/if}
    </div>
  {/if}
</div>
