<script lang="ts">
  type SyncConflictReasonCollection = string[]

  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault }: { vault: VaultState } = $props()

  function shortId(id: string): string {
    return id.length > 18 ? `${id.slice(0, 18)}...` : id
  }

  function conflictReasons(reasons: SyncConflictReasonCollection): string {
    return reasons.length > 0
      ? reasons.join(', ')
      : vault.t(I18N_KEYS.AppConflictKeyRotation)
  }
</script>

{#if vault.replacementConflicts.length > 0}
  <div
    role="status"
    data-testid="replacement-conflicts"
    class={`mx-3 my-2 min-w-0 max-w-2xl [overflow-wrap:anywhere] md:fixed md:left-4 md:right-4 md:z-50 md:mx-auto md:my-0 rounded-lg border border-warning/40 bg-popover/95 p-4 text-sm text-warning shadow-lg ${
      vault.securityConflicts.length > 0 ? 'md:bottom-32' : 'md:bottom-4'
    }`}
  >
    <p class="font-medium">{vault.t(I18N_KEYS.AppSecretSyncConflicts)}</p>
    <div class="mt-3 space-y-3">
      {#each vault.replacementConflicts as conflict (conflict)}
        <div class="rounded border border-warning/30 p-3">
          <p class="text-foreground">
            {(() => {
              const translationRequest: Parameters<typeof vault.t>[0] = {
                key: I18N_KEYS.AppConflictOriginal,
                replacements: {
                  id: shortId(conflict.oldSecretId),
                },
              }
              return vault.t(translationRequest)
            })()}
          </p>
          <div class="mt-2 flex flex-wrap gap-2">
            {#each conflict.candidateSecretIds as candidateSecretId (candidateSecretId)}
              <Button
                size="sm"
                class="max-md:h-auto max-md:min-h-11 max-md:max-w-full max-md:whitespace-normal max-md:[overflow-wrap:anywhere]"
                variant="secondary"
                disabled={vault.isSaving}
                onclick={() => {
                  const resolutionRequest: Parameters<
                    typeof vault.resolveReplacementConflict
                  >[0] = {
                    observed: conflict,
                    chosenSecretId: candidateSecretId,
                  }
                  void vault.resolveReplacementConflict(resolutionRequest)
                }}
              >
                {(() => {
                  const translationRequest2: Parameters<typeof vault.t>[0] = {
                    key: I18N_KEYS.AppConflictKeep,
                    replacements: {
                      id: shortId(candidateSecretId),
                    },
                  }
                  return vault.t(translationRequest2)
                })()}
              </Button>
            {/each}
          </div>
        </div>
      {/each}
    </div>
  </div>
{/if}

{#if vault.securityConflicts.length > 0}
  <div
    role="alert"
    data-testid="security-conflicts"
    class="mx-3 my-2 min-w-0 max-w-2xl [overflow-wrap:anywhere] md:fixed md:bottom-4 md:left-4 md:right-4 md:z-50 md:mx-auto md:my-0 rounded-lg border border-destructive/50 bg-popover/95 p-4 text-sm text-destructive shadow-lg"
  >
    <p class="font-medium">{vault.t(I18N_KEYS.AppSecurityConflict)}</p>
    <div class="mt-2 space-y-2 text-foreground">
      {#each vault.securityConflicts as conflict (conflict.events.join(':'))}
        <p>{conflictReasons(conflict.reasons)}</p>
      {/each}
    </div>
  </div>
{/if}
