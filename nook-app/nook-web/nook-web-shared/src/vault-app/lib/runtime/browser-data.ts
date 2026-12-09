import { err, ok, type Result } from "neverthrow";
import {
  VaultStorageFailure,
  VaultStorageFailureKind,
} from "$lib/runtime/storage-failure";
import { ApplicationRoutePresentation } from "$lib/content/legal";
import { WorkspaceLocation, WorkspaceRoute } from "$lib/app/workspace-route";
import { browserLogRuntime } from "$lib/runtime/log";

const LOCAL_DATA_RESET_CHANNEL = "nook-local-data-reset";

const LOCAL_DATA_STORAGE_LOCK = "nook-local-data-storage";

const LOCAL_DATA_STORAGE_GENERATION = "nook-local-data-storage-generation";

const TAB_ID = crypto.randomUUID();

/** Each tab that listens for local data deletion holds a lock named with
 * this prefix and its id while it is open, so the tab deleting the data
 * knows which tabs to wait for however busy they are. */
const TAB_PRESENCE_LOCK_PREFIX = "nook-tab-presence:";

enum LocalDataResetMessageType {
  Request = "request",
  Seen = "seen",
  Ready = "ready",
  Reload = "reload",
}

type LocalDataResetRequest = {
  type: LocalDataResetMessageType.Request;
  requestId: string;
  senderId: string;
};

type LocalDataResetSeen = {
  type: LocalDataResetMessageType.Seen;
  requestId: string;
  senderId: string;
  responderId: string;
};

enum LocalDataResetReadinessKind {
  Ready = "ready",
  Failed = "failed",
}

type LocalDataResetReadiness =
  | { kind: LocalDataResetReadinessKind.Ready }
  | {
      kind: LocalDataResetReadinessKind.Failed;
      failure: VaultStorageFailureKind;
    };

type LocalDataResetReady = {
  type: LocalDataResetMessageType.Ready;
  requestId: string;
  senderId: string;
  responderId: string;
  readiness: LocalDataResetReadiness;
};

type LocalDataResetReload = {
  type: LocalDataResetMessageType.Reload;
  senderId: string;
};

type LocalDataResetMessage =
  | LocalDataResetRequest
  | LocalDataResetSeen
  | LocalDataResetReady
  | LocalDataResetReload;

export enum TabScopedBrowserDataCleanupOutcome {
  Cleared = "cleared",
}

enum BrowserManagedStorageCleanupOutcome {
  Cleared = "cleared",
}

export enum RemoteLocalBrowserDataDeletionOutcome {
  Quiesced = "quiesced",
}

export enum LocalDataRecoverySupportOutcome {
  Available = "available",
}

export enum LocalDataRecoveryQuiescenceOutcome {
  Quiesced = "quiesced",
}

export enum LocalDataRecoveryReloadOutcome {
  Requested = "requested",
}

export enum NookDatabaseCleanupOutcome {
  Cleared = "cleared",
}

type BrowserDataCleanupOutcome =
  BrowserManagedStorageCleanupOutcome | NookDatabaseCleanupOutcome;

export enum LocalBrowserDataDeletionOutcome {
  Cleared = "cleared",
}

enum WasmLoggingSuspensionOutcome {
  Suspended = "suspended",
}

export type LocalDataStorageOperation<T, E = never> = {
  readonly generation: string;
  readonly lockMode?: LockMode;
  readonly operation: () => Result<T, E> | Promise<Result<T, E>>;
};

export class BrowserDataCleanupFailure extends VaultStorageFailure {
  constructor(readonly failures: readonly VaultStorageFailure[]) {
    super(VaultStorageFailureKind.BrowserCleanupFailed);
  }
}

/** Owns this browser host’s resources and interaction lifecycle. */
class BrowserDataLifecycle {
  private readonly sharedLockOptions: LockOptions = { mode: "shared" };
  private readonly exclusiveLockOptions: LockOptions = { mode: "exclusive" };

  constructor(private readonly browser: typeof globalThis) {}

  captureLocalDataStorageGeneration(): Result<string, VaultStorageFailure> {
    try {
      const generation = this.browser.localStorage.getItem(
        LOCAL_DATA_STORAGE_GENERATION,
      );
      return ok(typeof generation === "string" ? generation : "");
    } catch {
      return err(
        new VaultStorageFailure(VaultStorageFailureKind.GenerationUnavailable),
      );
    }
  }

  async runWithLocalDataStorageLock<T, E = never>(
    input: LocalDataStorageOperation<T, E>,
  ): Promise<Result<T, E | VaultStorageFailure>> {
    const run = () => {
      const generation = this.captureLocalDataStorageGeneration();
      if (generation.isErr()) return err(generation.error);
      if (generation.value !== input.generation)
        return err(
          new VaultStorageFailure(VaultStorageFailureKind.GenerationChanged),
        );
      return input.operation();
    };
    if (!("locks" in this.browser.navigator)) return run();
    try {
      return await this.browser.navigator.locks.request(
        LOCAL_DATA_STORAGE_LOCK,
        input.lockMode === "exclusive"
          ? this.exclusiveLockOptions
          : this.sharedLockOptions,
        run,
      );
    } catch {
      return err(new VaultStorageFailure(VaultStorageFailureKind.LockFailed));
    }
  }

  async runWithExclusiveLocalDataStorageLock<T, E = never>(
    operation: () => Result<T, E> | Promise<Result<T, E>>,
  ): Promise<Result<T, E | VaultStorageFailure>> {
    if (!("locks" in this.browser.navigator))
      return err(
        new VaultStorageFailure(VaultStorageFailureKind.LockUnavailable),
      );
    try {
      return await this.browser.navigator.locks.request(
        LOCAL_DATA_STORAGE_LOCK,
        this.exclusiveLockOptions,
        async () => {
          const result = await operation();
          try {
            this.browser.localStorage.setItem(
              LOCAL_DATA_STORAGE_GENERATION,
              this.browser.crypto.randomUUID(),
            );
          } catch {
            return err(
              new VaultStorageFailure(
                VaultStorageFailureKind.GenerationUnavailable,
              ),
            );
          }
          return result;
        },
      );
    } catch {
      return err(new VaultStorageFailure(VaultStorageFailureKind.LockFailed));
    }
  }

  private visibleCookiePaths(): string[] {
    const paths = new Set<string>(["/"]);
    const addPath = (path: string) => {
      if (!path.startsWith("/")) return;
      paths.add(path);
      paths.add(path.endsWith("/") ? path.slice(0, -1) || "/" : `${path}/`);
    };

    addPath(new ApplicationRoutePresentation("/").appPath());
    const segments = this.browser.window.location.pathname
      .split("/")
      .filter(Boolean);
    for (let length = 1; length <= segments.length; length += 1) {
      addPath(`/${segments.slice(0, length).join("/")}`);
    }
    return [...paths];
  }

  private clearAccessibleCookies(): void {
    const paths = this.visibleCookiePaths();
    const hostname = this.browser.window.location.hostname.toLowerCase();
    const labels = hostname.split(".").filter(Boolean);
    const domains = new Set<string>();
    if (labels.length === 1) {
      domains.add(hostname);
    } else {
      for (let index = 0; index < labels.length - 1; index += 1) {
        domains.add(labels.slice(index).join("."));
      }
    }
    for (const cookie of this.browser.document.cookie.split(";")) {
      const separator = cookie.indexOf("=");
      const name = (
        separator === -1 ? cookie : cookie.slice(0, separator)
      ).trim();
      if (!name) continue;
      for (const path of paths) {
        this.browser.document.cookie = `${name}=; Max-Age=0; Path=${path}; SameSite=Lax`;
        for (const domain of domains) {
          this.browser.document.cookie = `${name}=; Max-Age=0; Path=${path}; Domain=${domain}; SameSite=Lax`;
        }
      }
    }
  }

  clearTabScopedBrowserData(): Result<
    TabScopedBrowserDataCleanupOutcome,
    VaultStorageFailure
  > {
    try {
      this.browser.sessionStorage.clear();
      return ok(TabScopedBrowserDataCleanupOutcome.Cleared);
    } catch {
      return err(
        new VaultStorageFailure(VaultStorageFailureKind.BrowserCleanupFailed),
      );
    }
  }

  private async clearBrowserManagedStorage(): Promise<
    Result<BrowserManagedStorageCleanupOutcome, VaultStorageFailure>
  > {
    const failures: VaultStorageFailureKind[] = [];
    const operations: Array<() => void | Promise<void>> = [
      () => this.browser.localStorage.clear(),
      () => this.browser.sessionStorage.clear(),
      () => this.clearAccessibleCookies(),
      async () => {
        if (!("caches" in this.browser)) return;
        const names = await this.browser.caches.keys();
        await Promise.all(
          names.map((name) => this.browser.caches.delete(name)),
        );
      },
    ];
    for (const operation of operations) {
      try {
        await operation();
      } catch {
        failures.push(VaultStorageFailureKind.BrowserCleanupFailed);
      }
    }
    return failures.length
      ? err(
          new VaultStorageFailure(VaultStorageFailureKind.BrowserCleanupFailed),
        )
      : ok(BrowserManagedStorageCleanupOutcome.Cleared);
  }

  subscribeToLocalBrowserDataDeletion(
    handler: () => Promise<
      Result<RemoteLocalBrowserDataDeletionOutcome, VaultStorageFailure>
    >,
  ): Result<() => void, VaultStorageFailure> {
    if (!("BroadcastChannel" in this.browser)) return ok(() => {});
    let channel: BroadcastChannel;
    try {
      channel = new this.browser.BroadcastChannel(LOCAL_DATA_RESET_CHANNEL);
    } catch {
      return err(
        new VaultStorageFailure(VaultStorageFailureKind.BroadcastFailed),
      );
    }
    const handled = new Set<string>();
    const handleRequest = async (message: LocalDataResetMessage) => {
      if (
        message.type !== LocalDataResetMessageType.Request ||
        message.senderId === TAB_ID ||
        handled.has(message.requestId)
      )
        return;
      handled.add(message.requestId);
      try {
        const seenMessage: LocalDataResetMessage = {
          type: LocalDataResetMessageType.Seen,
          requestId: message.requestId,
          senderId: message.senderId,
          responderId: TAB_ID,
        };
        channel.postMessage(seenMessage);
      } catch {
        browserLogRuntime
          .createLogger("browser-data")
          .warn("Peer storage stop acknowledgement could not be sent");
      }
      let outcome: Result<
        RemoteLocalBrowserDataDeletionOutcome,
        VaultStorageFailure
      >;
      try {
        outcome = await handler();
      } catch {
        outcome = err(
          new VaultStorageFailure(VaultStorageFailureKind.PeerFailed),
        );
      }
      const readiness: LocalDataResetReadiness = outcome.isOk()
        ? { kind: LocalDataResetReadinessKind.Ready }
        : {
            kind: LocalDataResetReadinessKind.Failed,
            failure: outcome.error.kind,
          };
      try {
        const readyMessage: LocalDataResetMessage = {
          type: LocalDataResetMessageType.Ready,
          requestId: message.requestId,
          senderId: message.senderId,
          responderId: TAB_ID,
          readiness,
        };
        channel.postMessage(readyMessage);
      } catch {
        /* The requesting tab cannot acknowledge this peer and will fail its deadline. */
      }
    };
    channel.onmessage = (event: MessageEvent<LocalDataResetMessage>) => {
      if (event.data.type === LocalDataResetMessageType.Reload) {
        if (event.data.senderId !== TAB_ID)
          this.browser.window.location.reload();
        return;
      }
      void handleRequest(event.data);
    };
    // Held while this tab listens, so a tab deleting the data waits for this
    // one even when its main thread is too busy to answer at once.
    let releasePresence = () => {};
    if ("locks" in this.browser.navigator) {
      const presence = new Promise<void>((resolve) => {
        releasePresence = resolve;
      });
      try {
        void this.browser.navigator.locks
          .request(`${TAB_PRESENCE_LOCK_PREFIX}${TAB_ID}`, () => presence)
          .catch(() =>
            browserLogRuntime
              .createLogger("browser-data")
              .warn(
                "This tab could not announce itself to local data deletion",
              ),
          );
      } catch {
        channel.close();
        return err(new VaultStorageFailure(VaultStorageFailureKind.LockFailed));
      }
    }
    return ok(() => {
      channel.close();
      releasePresence();
    });
  }

  /** The other tabs listening for local data deletion, by the presence
   * locks they hold. */
  private async presentOtherTabs(): Promise<
    Result<ReadonlySet<string>, VaultStorageFailure>
  > {
    try {
      const snapshot = await this.browser.navigator.locks.query();
      const tabs = new Set<string>();
      for (const lock of snapshot.held ? snapshot.held : []) {
        const name = typeof lock.name === "string" ? lock.name : "";
        if (!name.startsWith(TAB_PRESENCE_LOCK_PREFIX)) continue;
        const tab = name.slice(TAB_PRESENCE_LOCK_PREFIX.length);
        if (tab !== TAB_ID) tabs.add(tab);
      }
      return ok(tabs);
    } catch {
      return err(new VaultStorageFailure(VaultStorageFailureKind.LockFailed));
    }
  }

  requireLocalDataRecoverySupport(): Result<
    LocalDataRecoverySupportOutcome,
    VaultStorageFailure
  > {
    return "BroadcastChannel" in this.browser &&
      "locks" in this.browser.navigator
      ? ok(LocalDataRecoverySupportOutcome.Available)
      : err(new VaultStorageFailure(VaultStorageFailureKind.LockUnavailable));
  }

  async quiesceOtherTabsForLocalRecovery(): Promise<
    Result<LocalDataRecoveryQuiescenceOutcome, VaultStorageFailure>
  > {
    const support = this.requireLocalDataRecoverySupport();
    if (support.isErr()) return err(support.error);
    let channel: BroadcastChannel;
    let request: LocalDataResetRequest;
    try {
      channel = new this.browser.BroadcastChannel(LOCAL_DATA_RESET_CHANNEL);
      request = {
        type: LocalDataResetMessageType.Request,
        requestId: this.browser.crypto.randomUUID(),
        senderId: TAB_ID,
      };
    } catch {
      return err(
        new VaultStorageFailure(VaultStorageFailureKind.BroadcastFailed),
      );
    }
    const seen = new Set<string>();
    const ready = new Map<string, LocalDataResetReadiness>();
    channel.onmessage = (event: MessageEvent<LocalDataResetMessage>) => {
      const message = event.data;
      if (
        message.type === LocalDataResetMessageType.Reload ||
        message.requestId !== request.requestId ||
        message.senderId !== TAB_ID ||
        message.type === LocalDataResetMessageType.Request
      )
        return;
      if (message.type === LocalDataResetMessageType.Seen)
        seen.add(message.responderId);
      if (message.type === LocalDataResetMessageType.Ready)
        ready.set(message.responderId, message.readiness);
    };
    let outcome: Result<
      LocalDataRecoveryQuiescenceOutcome,
      VaultStorageFailure
    > = ok(LocalDataRecoveryQuiescenceOutcome.Quiesced);
    try {
      try {
        channel.postMessage(request);
      } catch {
        outcome = err(
          new VaultStorageFailure(VaultStorageFailureKind.BroadcastFailed),
        );
      }
      // Every other tab that holds a presence lock is waited for, not only
      // those that answered within the first moments: a tab busy loading
      // answers late, and reloading it before it cleaned up keeps its data.
      const present = outcome.isOk()
        ? await this.presentOtherTabs()
        : ok<ReadonlySet<string>, VaultStorageFailure>(new Set());
      if (present.isErr()) outcome = err(present.error);
      if (outcome.isOk() && present.isOk()) {
        const deadline = Date.now() + 20_000;
        await new Promise((resolve) => setTimeout(resolve, 150));
        const waitedFor = () => new Set([...seen, ...present.value]);
        while ([...waitedFor()].some((tab) => !ready.has(tab))) {
          if (Date.now() >= deadline) {
            outcome = err(
              new VaultStorageFailure(VaultStorageFailureKind.PeerTimeout),
            );
            break;
          }
          await new Promise((resolve) => setTimeout(resolve, 50));
        }
        if (
          outcome.isOk() &&
          [...ready.values()].some(
            (value) => value.kind === LocalDataResetReadinessKind.Failed,
          )
        )
          outcome = err(
            new VaultStorageFailure(VaultStorageFailureKind.PeerFailed),
          );
      }
    } finally {
      channel.close();
    }
    if (outcome.isErr()) {
      await this.reloadQuiescedTabsAfterLocalRecovery();
    }
    return outcome;
  }

  async reloadQuiescedTabsAfterLocalRecovery(): Promise<
    Result<LocalDataRecoveryReloadOutcome, VaultStorageFailure>
  > {
    if (!("BroadcastChannel" in this.browser))
      return ok(LocalDataRecoveryReloadOutcome.Requested);
    let channel: BroadcastChannel;
    try {
      channel = new this.browser.BroadcastChannel(LOCAL_DATA_RESET_CHANNEL);
    } catch {
      return err(
        new VaultStorageFailure(VaultStorageFailureKind.BroadcastFailed),
      );
    }
    try {
      const reloadMessage: LocalDataResetMessage = {
        type: LocalDataResetMessageType.Reload,
        senderId: TAB_ID,
      };
      channel.postMessage(reloadMessage);
      await new Promise((resolve) => setTimeout(resolve, 50));
      return ok(LocalDataRecoveryReloadOutcome.Requested);
    } catch {
      return err(new VaultStorageFailure(VaultStorageFailureKind.ReloadFailed));
    } finally {
      channel.close();
    }
  }

  async deleteLocalBrowserData(
    clearNookDatabases: () => Promise<
      Result<NookDatabaseCleanupOutcome, VaultStorageFailure>
    >,
  ): Promise<Result<LocalBrowserDataDeletionOutcome, VaultStorageFailure>> {
    const support = this.requireLocalDataRecoverySupport();
    if (support.isErr()) return err(support.error);
    const peers = await this.quiesceOtherTabsForLocalRecovery();
    if (peers.isErr()) return err(peers.error);
    let outcome: Result<BrowserDataCleanupOutcome, VaultStorageFailure>;
    let logging: Result<WasmLoggingSuspensionOutcome, VaultStorageFailure>;
    try {
      await browserLogRuntime.suspendWasmLogging();
      logging = ok(WasmLoggingSuspensionOutcome.Suspended);
    } catch {
      logging = err(
        new VaultStorageFailure(VaultStorageFailureKind.LoggingCleanupFailed),
      );
    }
    if (logging.isErr()) outcome = err(logging.error);
    else {
      outcome = await this.runWithExclusiveLocalDataStorageLock(async () => {
        const database = await clearNookDatabases();
        const browser = await this.clearBrowserManagedStorage();
        if (database.isErr() && browser.isErr())
          return err(
            new BrowserDataCleanupFailure([database.error, browser.error]),
          );
        return database.isErr() ? err(database.error) : browser;
      });
    }
    const reloaded = await this.reloadQuiescedTabsAfterLocalRecovery();
    if (outcome.isErr()) return err(outcome.error);
    if (reloaded.isErr()) return err(reloaded.error);
    try {
      // A cleared browser starts over at device setup, not the landing page.
      this.browser.window.location.replace(
        new WorkspaceLocation(WorkspaceRoute.Setup).path,
      );
    } catch {
      return err(new VaultStorageFailure(VaultStorageFailureKind.ReloadFailed));
    }
    return ok(LocalBrowserDataDeletionOutcome.Cleared);
  }
}

export const browserDataLifecycle = new BrowserDataLifecycle(globalThis);
