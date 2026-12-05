import { Equal } from "effect";
import { SvelteSet } from "svelte/reactivity";
import type { StorageProvider } from "$lib/auth/providers";
import type { SyncActionsContext } from "$lib/vault/action-contexts";

/** A single all-provider pass. Only completed pulls of the same binding
 * may stand in for the otherwise identical remote join merge. */
export class ProviderRosterRound {
  readonly providers: readonly StorageProvider[];
  private readonly pulled = new SvelteSet<string>();
  private readonly authenticated: boolean;
  private readonly epoch: number;
  private readonly vault: SyncActionsContext["activeVault"];
  private readonly manager: ReturnType<SyncActionsContext["admitManager"]>;

  constructor(private readonly state: SyncActionsContext) {
    this.providers = $state.snapshot(state.syncProviders);
    this.authenticated = state.isAuthenticated;
    this.epoch = state.sessionEpoch;
    this.vault = state.activeVault;
    this.manager = state.admitManager();
  }

  get current(): boolean {
    const admitted = this.state.admitManager();
    return (
      this.state.sessionEpoch === this.epoch &&
      this.state.isAuthenticated === this.authenticated &&
      this.state.activeVault === this.vault &&
      !this.state.localDataDeletionStarted &&
      this.manager.isOk() &&
      admitted.isOk() &&
      this.manager.value === admitted.value
    );
  }

  accepts(providerId: string): boolean {
    const live = this.state.providers.find((row) => row.id === providerId);
    return this.current && Boolean(live && this.sameMount(live));
  }

  sameMount(provider: StorageProvider): boolean {
    const original = this.providers.find((entry) => entry.id === provider.id);
    // Checkpoint publication replaces the row. Ignore only presentation and
    // progress, never a changed account, target, credential or vault scope.
    return Boolean(
      original &&
      original.createdAt === provider.createdAt &&
      Equal.equals(original.storeId, $state.snapshot(provider.storeId)) &&
      Equal.equals(original.provider, $state.snapshot(provider.provider)),
    );
  }

  record(provider: StorageProvider): void {
    if (this.accepts(provider.id) && this.sameMount(provider))
      this.pulled.add(provider.id);
  }

  includes(provider: StorageProvider): boolean {
    return (
      this.accepts(provider.id) &&
      this.pulled.has(provider.id) &&
      this.sameMount(provider)
    );
  }
}
