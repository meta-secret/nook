<script lang="ts">
  import { Effect } from 'effect'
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

  // The panel transfers completed reports here. Release the previous report
  // on replacement or teardown, independently of any language changes.
  $effect(() => {
    const report = result
    return () => {
      switch (report) {
        case false:
          return
        default:
          report.free()
      }
    }
  })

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
    // The WASM getter returns a fresh array of owned handles. Release the
    // entire batch even if one of the translations fails.
    const skips = report.passkeySkips
    const reasons = Effect.runSync(
      Effect.sync(() => skips.map((skip) => skip.message(vault.translations))).pipe(
        Effect.ensuring(
          Effect.sync(() => {
            for (const skip of skips) skip.free()
          }),
        ),
      ),
    )
    return {
      imported: vault.t(imported),
      skipped: vault.t(skipped),
      passkeys,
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
      {#if result.skippedPasskeys > 0}
        <p class="font-medium text-warning" data-testid="import-skipped-passkeys">
          {vault.t(labels.passkeys)}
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
