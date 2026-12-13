import { err } from "neverthrow";
import { NookKeyringLocalAccessKind } from "$app-wasm";
import type { VaultState } from "$lib/vault.svelte";
import {
  KeyringDirectoryLoadKind,
  KeyringDirectoryReader,
  type KeyringDirectoryLoadState,
} from "$lib/components/devices-access/keyring-directory-view";

/** A busy vault engine can refuse a read; retry before showing a failure. */
export const KEYRING_DIRECTORY_RETRY_DELAYS_MS: readonly number[] = [
  0, 300, 1000, 3000,
];

/**
 * Reads the keyring directory for the keyrings hub. A re-read keeps the
 * current cards on screen so a refresh never blanks the page; the last read
 * lives on the vault state, so a hub mounted later starts from it too.
 */
export class KeyringDirectoryLoader {
  private generation = 0;

  constructor(private readonly vault: VaultState) {}

  get state(): KeyringDirectoryLoadState {
    return this.vault.keyringDirectory;
  }

  private set state(state: KeyringDirectoryLoadState) {
    this.vault.keyringDirectory = state;
  }

  /** The name of the keyring this browser uses; empty until the directory
   * is read, or while it has none. */
  get currentLabel(): string {
    const state = this.state;
    if (state.kind !== KeyringDirectoryLoadKind.Ready) return "";
    const current = state.view.keyrings.find(
      (keyring) =>
        keyring.localAccess === NookKeyringLocalAccessKind.CurrentBrowser,
    );
    return current ? current.label : "";
  }

  async reload(): Promise<void> {
    const generation = ++this.generation;
    // Several mounted surfaces share this directory across session changes.
    const epoch = this.vault.sessionEpoch;
    for (const delay of KEYRING_DIRECTORY_RETRY_DELAYS_MS) {
      if (delay > 0) {
        await new Promise<void>((resolve) => setTimeout(resolve, delay));
      }
      if (generation !== this.generation || epoch !== this.vault.sessionEpoch)
        return;
      // Before the vault engine is ready there is nothing to read yet; the
      // caller reloads once the manager is admitted.
      if (this.vault.admitManager().isErr()) return;
      // Read through the storage queue: a read that overlaps a lock or a
      // sync would borrow the engine twice and fail that operation.
      const loaded = await this.vault.enqueueStorage(() => {
        const manager = this.vault.admitManager();
        return manager.isErr()
          ? err(manager.error)
          : new KeyringDirectoryReader(manager.value).load();
      });
      if (generation !== this.generation || epoch !== this.vault.sessionEpoch)
        return;
      if (loaded.isOk()) {
        this.state = {
          kind: KeyringDirectoryLoadKind.Ready,
          view: loaded.value.directory,
        };
        return;
      }
      if (this.state.kind !== KeyringDirectoryLoadKind.Ready) {
        this.state = { kind: KeyringDirectoryLoadKind.Failed };
      }
    }
  }
}
