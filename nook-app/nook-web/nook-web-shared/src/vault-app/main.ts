import { mount, type ComponentProps, type MountOptions } from "svelte";
import { err, ok, type Result } from "neverthrow";
import "./app.css";
import { RecoveryView, simpleReleaseArchive } from "$lib/app/release-archive";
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
      let status = SimpleVaultMigrationStatus.Ready;
      const releases =
        simpleReleaseArchive.matches && simpleReleaseArchive.supported;
      if (this.application === VaultApplication.Simple && !releases) {
        const check = Effect.tryPromise(() => simple_vault_migration_status());
        const format = await Effect.runPromise(Effect.result(check));
        if (format._tag === "Failure") {
          const recoveryTarget = startupShell.showStorageFormatUnavailable();
          const { default: Recovery } =
            await import("./lib/components/app/StartupRecovery.svelte");
          switch (
            document.getElementById("app") === target &&
            target.contains(recoveryTarget)
          ) {
            case true:
              break;
            case false:
              return err(VaultMountFailure.DetachedTarget);
          }
          const options: MountOptions<ComponentProps<typeof Recovery>> = {
            target: recoveryTarget,
            props: {
              locale: startupShell.locale,
              view: RecoveryView.FailedCheck,
            },
          };
          mount(Recovery, options);
          return err(VaultMountFailure.StorageFormatUnavailable);
        }
        status = format.success;
      }
      let outcome: VaultMountOutcome;
      if (releases) {
        const { default: Releases } =
          await import("./lib/components/app/SimpleReleasesPage.svelte");
        if (!target.isConnected || document.getElementById("app") !== target)
          return err(VaultMountFailure.DetachedTarget);
        const options: MountOptions<ComponentProps<typeof Releases>> = {
          target,
          props: {},
        };
        mount(Releases, options);
        outcome = VaultMountOutcome.Mounted;
      } else if (status === SimpleVaultMigrationStatus.Ready) {
        const { default: App } = await import("./App.svelte");
        if (!target.isConnected || document.getElementById("app") !== target)
          return err(VaultMountFailure.DetachedTarget);
        const mountOptions: MountOptions<ComponentProps<typeof App>> = {
          target,
        };
        mount(App, mountOptions);
        outcome = VaultMountOutcome.Mounted;
      } else {
        const { default: Gate } =
          await import("./lib/components/VaultMigrationGate.svelte");
        if (!target.isConnected || document.getElementById("app") !== target)
          return err(VaultMountFailure.DetachedTarget);
        const props: ComponentProps<typeof Gate> = {
          locale: startupShell.locale,
          status,
        };
        const options: MountOptions<typeof props> = { target, props };
        mount(Gate, options);
        outcome = VaultMountOutcome.MigrationOffered;
      }
      startupShell.remove();
      return ok(outcome);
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
