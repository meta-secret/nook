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
    return reasons.length > 0 ? reasons.join(', ') : 'key epoch rotation'
  }
</script>

{#if vault.replacementConflicts.length > 0}
  <div
    class={`fixed left-4 right-4 z-50 mx-auto max-w-2xl rounded-lg border border-warning/40 bg-popover/95 p-4 text-sm text-warning shadow-lg ${
      vault.securityConflicts.length > 0 ? 'bottom-32' : 'bottom-4'
    }`}
  >
    <p class="font-medium">{vault.t(I18N_KEYS.AppSecretSyncConflicts)}</p>
    <div class="mt-3 space-y-3">
      {#each vault.replacementConflicts as conflict (conflict.oldSecretId)}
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
                variant="secondary"
                disabled={vault.isSaving}
                onclick={() => {
                  const resolutionRequest: Parameters<
                    typeof vault.resolveReplacementConflict
                  >[0] = {
                    oldSecretId: conflict.oldSecretId,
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
    class="fixed bottom-4 left-4 right-4 z-50 mx-auto max-w-2xl rounded-lg border border-destructive/50 bg-popover/95 p-4 text-sm text-destructive shadow-lg"
  >
    <p class="font-medium">{vault.t(I18N_KEYS.AppSecurityConflict)}</p>
    <div class="mt-2 space-y-2 text-foreground">
      {#each vault.securityConflicts as conflict (conflict.events.join(':'))}
        <p>{conflictReasons(conflict.reasons)}</p>
      {/each}
    </div>
  </div>
{/if}
