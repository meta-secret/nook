import { mount, type ComponentProps, type MountOptions } from "svelte";
import { err, ok, type Result } from "neverthrow";
import "./app.css";
import {
  configured_vault_application,
  simple_vault_migration_status,
  SimpleVaultMigrationStatus,
  VaultApplication,
} from "$app-wasm";
import { Effect } from "effect";
import { VaultStartupShell } from "$lib/app/startup-shell";
import { vaultApplicationRuntime } from "$lib/runtime/wasm-bootstrap";

export enum VaultMountFailure {
  MissingTarget = "missing-target",
  EngineUnavailable = "engine-unavailable",
  ApplicationMismatch = "application-mismatch",
  StorageFormatUnavailable = "storage-format-unavailable",
  DetachedTarget = "detached-target",
  RenderUnavailable = "render-unavailable",
}

export enum VaultMountOutcome {
  MigrationOffered = "migration-offered",
  Mounted = "mounted",
}

class VaultAppMount {
  constructor(private readonly application: VaultApplication) {}
  async mount(): Promise<Result<VaultMountOutcome, VaultMountFailure>> {
    const target = document.getElementById("app");
    if (!target) return err(VaultMountFailure.MissingTarget);
    const startupShellRequest: ConstructorParameters<
      typeof VaultStartupShell
    >[0] = { target };
    const startupShell = new VaultStartupShell(startupShellRequest);
    const ready = await vaultApplicationRuntime.ensureAppWasm(this.application);
    if (ready.isErr()) {
      startupShell.showUnavailable();
      return err(VaultMountFailure.EngineUnavailable);
    }
    // Dynamic module loading and Svelte mount are foreign runtime boundaries.
    try {
      if (configured_vault_application() !== this.application) {
        startupShell.showUnavailable();
        return err(VaultMountFailure.ApplicationMismatch);
      }
      if (this.application === VaultApplication.Simple) {
        const check = Effect.tryPromise(() => simple_vault_migration_status());
        const format = await Effect.runPromise(Effect.result(check));
        if (format._tag === "Failure") {
          startupShell.showStorageFormatUnavailable();
          return err(VaultMountFailure.StorageFormatUnavailable);
        }
        if (format.success !== SimpleVaultMigrationStatus.Ready) {
          const { default: Gate } =
            await import("./lib/components/VaultMigrationGate.svelte");
          if (!target.isConnected || document.getElementById("app") !== target)
            return err(VaultMountFailure.DetachedTarget);
          const props: ComponentProps<typeof Gate> = {
            messages: startupShell.messages,
            status: format.success,
          };
          const options: MountOptions<typeof props> = { target, props };
          mount(Gate, options);
          startupShell.remove();
          return ok(VaultMountOutcome.MigrationOffered);
        }
      }
      const { default: App } = await import("./App.svelte");
      if (!target.isConnected || document.getElementById("app") !== target)
        return err(VaultMountFailure.DetachedTarget);
      const mountOptions: MountOptions<ComponentProps<typeof App>> = { target };
      mount(App, mountOptions);
      startupShell.remove();
      return ok(VaultMountOutcome.Mounted);
    } catch {
      startupShell.showUnavailable();
      return err(VaultMountFailure.RenderUnavailable);
    }
  }
}

/** The browser entrypoint renders failure and records its concrete terminal cause. */
class VaultApplicationEntrypoint {
  async start(application: VaultApplication): Promise<void> {
    const result = await new VaultAppMount(application).mount();
    if (result.isErr())
      console.error("Vault application startup failed", result.error);
  }
}
export const vaultApplicationEntrypoint = new VaultApplicationEntrypoint();
