import type { WelcomeHeader } from "../app/welcome-header.svelte";
import type { ReturningVault } from "./returning-vault";

/** Locking a newly created vault can leave its provisional directory visible
 * until the locked hub publishes its first read. Only that read may resume Back. */
export class RecoveryReturn {
  private pending = $state.raw<(() => void) | false>(false);

  constructor(private readonly mobile: ReturningVault) {
    $effect(() => {
      if (!this.pending) return;
      this.pending();
      if (!this.pending) return;
      const cancel = () => {
        this.pending = false;
      };
      window.addEventListener("pointerdown", cancel, true);
      window.addEventListener("keydown", cancel, true);
      window.addEventListener("popstate", cancel);
      return () => {
        window.removeEventListener("pointerdown", cancel, true);
        window.removeEventListener("keydown", cancel, true);
        window.removeEventListener("popstate", cancel);
      };
    });
  }

  restore(header: WelcomeHeader): void {
    const { mobile } = this;
    const { vault } = mobile;
    const action = "mobile-returning-recover";
    if (mobile.home) {
      header.returningAction = action;
      return;
    }
    const keyring = mobile.provisionalKeyring;
    if (!mobile.homeRoute || !keyring) return;
    const epoch = vault.sessionEpoch;
    const section = vault.workspaceSection;
    const directory = vault.keyringDirectory;
    const path = window.location.pathname;
    this.pending = () => {
      if (
        !mobile.homeRoute ||
        vault.sessionEpoch !== epoch ||
        vault.workspaceSection !== section ||
        vault.keyringRecoveryOpen ||
        (!vault.localVaultPresent && !vault.localVaults.length) ||
        window.location.pathname !== path
      ) {
        this.pending = false;
        return;
      }
      if (vault.keyringDirectory === directory) return;
      this.pending = false;
      if (mobile.home && mobile.current?.keyringId === keyring)
        header.returningAction = action;
    };
  }
}
