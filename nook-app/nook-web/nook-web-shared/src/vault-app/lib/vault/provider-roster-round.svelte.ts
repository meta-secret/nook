import { Equal } from "effect";
import { SvelteSet } from "svelte/reactivity";
import type { StorageProvider } from "$lib/auth/providers";
import type { SyncActionsContext } from "$lib/vault/action-contexts";

/** A single all-provider pass. Only completed pulls of the same binding
 * replace a remote join merge. An advisory deferral only cancels an extra
 * wake for that mount; ordinary synchronization remains due. */
export class ProviderRosterRound {
  readonly providers: readonly StorageProvider[];
  private readonly pulled = new SvelteSet<string>();
  private readonly deferred = new SvelteSet<string>();
  private readonly unchanged = new SvelteSet<string>();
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

  get mountsCurrent(): boolean {
    if (!this.current) return false;
    const live = this.state.syncProviders;
    return (
      live.length === this.providers.length &&
      live.every((row) => this.sameMount(row))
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

  recordUnchanged(provider: StorageProvider): void {
    if (this.accepts(provider.id) && this.sameMount(provider))
      this.unchanged.add(provider.id);
  }

  get allUnchanged(): boolean {
    return (
      this.providers.length > 0 &&
      this.unchanged.size === this.providers.length &&
      this.mountsCurrent
    );
  }

  deferWake(provider: StorageProvider): void {
    if (this.accepts(provider.id) && this.sameMount(provider))
      this.deferred.add(provider.id);
  }

  get allDeferred(): boolean {
    return (
      this.providers.length > 0 && this.deferred.size === this.providers.length
    );
  }

  includes(provider: StorageProvider): boolean {
    return (
      this.accepts(provider.id) &&
      (this.pulled.has(provider.id) || this.deferred.has(provider.id)) &&
      this.sameMount(provider)
    );
  }
}
