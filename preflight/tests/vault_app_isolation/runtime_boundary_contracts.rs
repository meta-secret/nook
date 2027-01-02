use super::*;

#[test]
fn vault_app_library_root_is_package_oriented() -> anyhow::Result<()> {
    let lib_root = RepositoryFixture::repository_root()
        .join("nook-app/nook-web/nook-web-shared/src/vault-app/lib");
    let mut root_files = fs::read_dir(&lib_root)?
        .map(|entry| entry.map(|value| value.path()))
        .collect::<Result<Vec<_>, _>>()?;
    root_files.retain(|path| path.is_file());
    root_files.sort();

    let mut expected_root_files = ["nook.ts", "utils.ts", "vault.svelte.ts"]
        .map(|name| lib_root.join(name))
        .to_vec();
    expected_root_files.sort();
    assert_eq!(root_files, expected_root_files);

    for package in [
        "app",
        "auth",
        "auth/google",
        "auth/icloud",
        "components",
        "content",
        "enrollment",
        "extension",
        "runtime",
        "vault",
    ] {
        assert!(lib_root.join(package).is_dir(), "missing {package} package");
    }

    Ok(())
}

#[test]
fn vault_apps_keep_their_own_dev_dependency_caches() -> anyhow::Result<()> {
    // Both apps link node_modules to the web app's, and the isolation suite
    // starts their dev servers together: a shared dependency cache lets one
    // server rewrite what the other's first page is loading.
    let root = RepositoryFixture::repository_root();
    let simple_config = root.read("nook-app/nook-web/nook-vault-simple/vite.config.ts")?;
    let sentinel_config = root.read("nook-app/nook-web/nook-vault-sentinel/vite.config.ts")?;
    assert!(simple_config.contains("cacheDir: new URL(\"./node_modules/.vite-simple\""));
    assert!(sentinel_config.contains("cacheDir: new URL(\"./node_modules/.vite-sentinel\""));
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one runtime contract verifies all Rust-owned application boundaries"
)]
fn vault_apps_keep_rust_owned_runtime_boundaries() -> anyhow::Result<()> {
    let root = RepositoryFixture::repository_root();
    let sentinel_config = root.read("nook-app/nook-web/nook-vault-sentinel/vite.config.ts")?;
    assert!(!sentinel_config.contains("__NOOK_APP_KIND__"));
    let recognizes_pathname = sentinel_config.contains("pathname ===");
    let recognizes_extension_connect = sentinel_config.contains("/extension-connect");
    assert!(recognizes_pathname && recognizes_extension_connect);
    assert!(!sentinel_config.contains("extension-connect.html"));

    let simple_config = root.read("nook-app/nook-web/nook-vault-simple/vite.config.ts")?;
    assert!(!simple_config.contains("__NOOK_APP_KIND__"));
    assert!(simple_config.contains("extension-connect"));

    let wasm_bridge =
        root.read("nook-app/nook-web/nook-web-shared/src/vault-app/lib/runtime/wasm-bootstrap.ts")?;
    assert!(wasm_bridge.contains("configure_vault_application(application)"));
    let wasm_vault_api = format!(
        "{}\n{}",
        root.read("nook-app/nook-platform/nook-wasm/src/vault_api.rs")?,
        root.read("nook-app/nook-platform/nook-wasm/src/vault_api_local.rs")?,
    );
    for rust_owned_api in [
        "application: nook_core::VaultApplication",
        "-> nook_core::VaultApplication",
        "configured_vault_application_supports_extension",
        "configured_vault_application_is_simple",
        "configured_vault_application_is_sentinel",
        "simple_vault_app_url",
    ] {
        assert!(wasm_vault_api.contains(rust_owned_api));
    }
    assert!(!wasm_vault_api.contains("application_name: &str"));
    for retired_typescript_module in ["app-kind.ts", "app-lifecycle-state.ts"] {
        assert!(
            !root
                .join("nook-app/nook-web/nook-web-shared/src/vault-app/lib")
                .join(retired_typescript_module)
                .exists()
        );
    }
    let browser_operations =
        root.read("nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/creation-queue.ts")?;
    for browser_lifecycle_enum in ["PendingVaultCreationKind", "VaultCreationQueueKind"] {
        assert!(browser_operations.contains(browser_lifecycle_enum));
    }
    assert!(!browser_operations.contains("DeviceProtectedOperationState"));

    let shared_entry = root.read("nook-app/nook-web/nook-web-shared/src/vault-app/main.ts")?;
    assert!(shared_entry.contains("vaultApplicationRuntime.ensureAppWasm(this.application)"));
    assert!(shared_entry.contains("import(\"./App.svelte\")"));
    assert!(!shared_entry.contains("await Promise.all"));
    assert!(shared_entry.contains("new VaultStartupShell"));
    assert!(shared_entry.contains("startupShell.showUnavailable()"));
    assert!(shared_entry.contains("return err(VaultMountFailure.RenderUnavailable)"));
    assert!(!shared_entry.contains("companionWasmReady"));
    assert!(
        shared_entry
            .find("new VaultStartupShell")
            .unwrap_or(usize::MAX)
            < shared_entry
                .find("vaultApplicationRuntime.ensureAppWasm(this.application)")
                .unwrap_or(0),
        "the startup shell must render before the vault WASM gate"
    );
    assert!(
        shared_entry
            .find("vaultApplicationRuntime.ensureAppWasm(this.application)")
            .unwrap_or(usize::MAX)
            < shared_entry.find("import(\"./App.svelte\")").unwrap_or(0),
        "the vault WASM must initialize before application modules can call its exports"
    );
    let remove_shell = shared_entry.find("startupShell.remove()").unwrap_or(0);
    for mount in [
        "mount(App, mountOptions)",
        "mount(Gate, options)",
        "mount(Releases, options)",
    ] {
        assert!(
            shared_entry.find(mount).unwrap_or(usize::MAX) < remove_shell,
            "the startup shell must remain connected until {mount}"
        );
    }
    let unified_entry = root.read("nook-app/nook-web/nook-web-app/src/main.ts")?;
    assert!(
        unified_entry
            .contains("vaultApplicationEntrypoint.start(VaultApplication.UnifiedDevelopment)")
    );
    assert!(unified_entry.contains("configureVaultExtensionConnectScopeRuntime()"));
    assert!(!unified_entry.contains("companionWasmReady"));
    for (entry, expected_kind) in [
        (
            "nook-app/nook-web/nook-vault-simple/src/main.ts",
            "vaultApplicationEntrypoint.start(VaultApplication.Simple)",
        ),
        (
            "nook-app/nook-web/nook-vault-sentinel/src/main.ts",
            "vaultApplicationEntrypoint.start(VaultApplication.Sentinel)",
        ),
    ] {
        assert!(root.read(entry)?.contains(expected_kind));
    }
    let simple_entry = root.read("nook-app/nook-web/nook-vault-simple/src/main.ts")?;
    assert!(simple_entry.contains("configureVaultExtensionConnectScopeRuntime()"));
    let sentinel_entry = root.read("nook-app/nook-web/nook-vault-sentinel/src/main.ts")?;
    assert!(!sentinel_entry.contains("configureVaultExtensionConnectScopeRuntime"));
    assert!(!shared_entry.contains("configureExtensionConnectScopeRuntime"));

    let dockerignore = root.read(".dockerignore")?;
    assert!(
        dockerignore.contains("nook-app/nook-web/nook-web-shared/src/vault-app/lib/nook-wasm*")
    );
    assert!(
        dockerignore
            .contains("nook-app/nook-web/nook-web-shared/src/extension/nook-companion-wasm*")
    );
    for ignored in [
        "**/target",
        "preflight/target",
        "**/node_modules",
        "**/dist",
        "**/test-results",
        "**/playwright-report",
        "**/coverage",
    ] {
        assert!(dockerignore.lines().any(|line| line == ignored));
    }
    Ok(())
}

#[test]
fn locked_enrollment_hands_only_the_encrypted_code_to_device_setup() -> anyhow::Result<()> {
    let root = RepositoryFixture::repository_root();
    let state = root.read(
        "nook-app/nook-web/nook-web-shared/src/vault-app/lib/vault/runtime-state.svelte.ts",
    )?;
    let readiness = section(&state, "get deviceProtectionReady(): boolean {", "\n  }");
    assert!(readiness.contains("this.deviceProtectionStatus === DeviceProtectionStatus.Unlocked"));

    let app = root.read("nook-app/nook-web/nook-web-shared/src/vault-app/App.svelte")?;
    let admission = section(
        &app,
        "async function handleUseEnrollmentCode(request: EnrollmentCodeUseRequest) {",
        "\n  }",
    );
    let (locked, unlocked) = admission
        .split_once("return")
        .context("locked enrollment must return before submitting the invitation")?;
    assert!(locked.contains("if (!vault.deviceProtectionReady)"));
    let retained: Vec<_> = locked
        .lines()
        .map(str::trim)
        .filter(|line| line.contains("request"))
        .collect();
    assert_eq!(
        retained,
        ["vault.prefillEnrollmentCode = request.code"],
        "passwords, provider keys, and grants must stay out of the unlock handoff"
    );
    assert!(unlocked.contains("await vault.connectWithEnrollmentCode(request)"));
    Ok(())
}
