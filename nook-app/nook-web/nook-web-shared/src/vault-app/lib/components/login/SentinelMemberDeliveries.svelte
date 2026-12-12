<script lang="ts">
  import { I18N_KEYS } from "../../../../generated/i18n-keys";
  import EnrollmentQrCode from "$lib/components/EnrollmentQrCode.svelte";
  import { Textarea } from "$lib/components/ui/textarea";
  import SentinelCopyButton from "./SentinelCopyButton.svelte";
  import { SentinelDashboard } from "./sentinel-dashboard-state";
  import type { SentinelDashboardView } from "./sentinel-dashboard-surface-contract";

  let {
    vault,
    dashboard,
    memberDeliveries,
  }: Pick<SentinelDashboardView, "vault" | "memberDeliveries"> & {
    dashboard: SentinelDashboard;
  } = $props();
</script>

{#each memberDeliveries as delivery, index (delivery.deviceId)}
  {@const card = dashboard === SentinelDashboard.CardStack}
  {@const participant: Parameters<typeof vault.t>[0] = {
    key: I18N_KEYS.LoginSentinelGenesisNumberedParticipant,
    replacements: { number: String(index + 2) },
  }}
  <div
    class={[
      "grid",
      card && "gap-4 border border-foreground/10 bg-card p-4 sm:grid-cols-[120px_1fr]",
      !card && "mt-4 gap-3 sm:grid-cols-[110px_1fr]",
    ]}
    data-testid="sentinel-genesis-delivery"
  >
    <EnrollmentQrCode
      enrollmentLink={delivery.payload}
      fallbackLabel={vault.t(I18N_KEYS.LoginSentinelQrTooLong)}
      loadingLabel={vault.t(I18N_KEYS.LoginSentinelGenesisQrLoading)}
      dense
    />
    <div class:space-y-2={card}>
      <p class={[card && "text-sm font-semibold", !card && "text-xs"]}>
        {vault.t(participant)}
      </p>
      <Textarea
        variant="code"
        class={[
          "min-h-20 rounded-none py-3",
          card && "border-foreground/15 text-foreground",
          !card && "mt-2 bg-card",
        ]}
        readonly
        data-testid="sentinel-genesis-delivery-output"
        value={delivery.payload}
      />
      <SentinelCopyButton
        {vault}
        payload={delivery.payload}
        variant="terminal"
        class="inline-flex items-center gap-2 border-current/30"
        testId="sentinel-genesis-copy-delivery"
      />
    </div>
  </div>
{/each}
