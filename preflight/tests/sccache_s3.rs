#![allow(clippy::unnecessary_wraps)]

#[path = "support/repository_files.rs"]
mod repository_files;

use repository_files::{RepositoryFixture, RepositoryPathRead};

use anyhow::Context;

#[test]
fn sccache_uses_authenticated_seaweedfs_s3_without_docker_host_routing() -> anyhow::Result<()> {
    let app_tasks = RepositoryFixture::repository_root().read("nook-app/Taskfile.yml")?;
    let platform_tasks =
        RepositoryFixture::repository_root().read("nook-app/nook-platform/Taskfile.yml")?;
    let sccache_tasks = format!("{app_tasks}\n{platform_tasks}");
    for required in [
        "https://sccache.dev.nokey.sh",
        "${HOME}/.nook/cache/sccache-access-key",
        "${HOME}/.nook/cache/sccache-secret-key",
        "~/.nook/cache/",
        "missing S3 credentials",
        "SCCACHE_OPTIONAL=1",
        "Refusing to compile without sccache",
        "SeaweedFS S3 is unavailable",
        "Refusing to compile without a healthy remote sccache backend",
        "SeaweedFS S3 sccache is healthy",
    ] {
        assert!(
            sccache_tasks.contains(required),
            "SeaweedFS sccache configuration is missing: {required}"
        );
    }
    assert!(
        !sccache_tasks.contains("{{.REPO_ROOT}}/.nook/cache/")
            && !sccache_tasks.contains("repo .nook/cache"),
        "local sccache credentials must live only under ~/.nook/cache"
    );
    assert!(
        !sccache_tasks.contains("print $4; exit") && !sccache_tasks.contains("print $2; exit"),
        "pipefail-safe Docker inspection must consume complete output instead of SIGPIPEing the producer"
    );
    assert!(
        !sccache_tasks.contains("SCCACHE_REDIS")
            && !sccache_tasks.contains("redis-password")
            && !sccache_tasks.contains("rediss://"),
        "Taskfile must not retain Redis sccache wiring"
    );
    let dockerignore = RepositoryFixture::repository_root().read(".dockerignore")?;
    assert!(
        dockerignore.lines().any(|line| line == ".nook"),
        "ignored local credentials must never enter a Docker build context"
    );
    for dockerfile_ignore in [
        "nook-app/nook-platform/nook-core/Dockerfile.dockerignore",
        "nook-app/nook-platform/nook-wasm/Dockerfile.dockerignore",
    ] {
        assert!(
            RepositoryFixture::repository_root()
                .read(dockerfile_ignore)?
                .lines()
                .any(|line| line == "**/docker-bake.hcl"),
            "{dockerfile_ignore} must keep Bake policy out of source-sensitive Rust COPY layers"
        );
    }

    let bake = RepositoryFixture::repository_root().read("nook-app/docker-bake.hcl")?;
    assert!(!bake.contains("variable \"SCCACHE_ENDPOINT\""));
    assert!(!bake.contains("variable \"SCCACHE_BUCKET\""));
    assert!(!bake.contains("variable \"SCCACHE_S3_MODE\""));
    assert!(bake.contains("variable \"SCCACHE_S3_ACCESS_KEY_FILE\""));
    assert!(bake.contains("variable \"SCCACHE_S3_SECRET_KEY_FILE\""));
    assert!(bake.contains("sccache_secrets ="));
    assert!(bake.contains("target \"_sccache\""));
    assert!(bake.contains("secret = sccache_secrets"));
    assert!(!bake.contains("extra-hosts"));
    assert!(!bake.contains("SCCACHE_REDIS"));

    let rust_base = RepositoryFixture::repository_root()
        .read("nook-app/nook-platform/docker/rust/base/Dockerfile")?;
    assert!(rust_base.contains("ENV SCCACHE_ENDPOINT=https://sccache.dev.nokey.sh"));
    assert!(rust_base.contains("ENV SCCACHE_BUCKET=nook-sccache"));
    assert!(rust_base.contains("ENV NOOK_SCCACHE_S3_MODE=external"));
    assert!(!rust_base.contains("ARG SCCACHE_"));
    assert!(rust_base.contains("SCCACHE_SERVER_UDS=/tmp/nook-sccache.sock"));

    for path in [
        "nook-app/Taskfile.yml",
        "nook-app/nook-platform/docker/Taskfile.yml",
        "nook-app/docker-bake.hcl",
        "nook-app/nook-platform/docker/rust/base/Dockerfile",
    ] {
        assert!(
            !RepositoryFixture::repository_root()
                .read(path)?
                .contains("host.docker.internal")
                && !RepositoryFixture::repository_root()
                    .read(path)?
                    .contains("SCCACHE_REDIS_HOST_IP"),
            "{path} must not route the compiler cache through the Docker host"
        );
    }

    assert!(
        !RepositoryFixture::repository_root()
            .join("nook-app/docker/resolve-docker-host-ip.sh")
            .exists()
    );
    Ok(())
}

#[test]
fn trusted_github_actions_share_compiler_objects_without_weakening_prs() -> anyhow::Result<()> {
    let root = RepositoryFixture::repository_root();
    root.assert_hosted_docker_builds_connect_scoped_compiler_cache()?;
    root.assert_workflows_scope_cache_credentials()?;
    root.assert_rust_build_cache_boundary()?;
    Ok(())
}

#[test]
fn dockerized_loom_verify_mounts_the_inherited_sccache_credentials() -> anyhow::Result<()> {
    let root = RepositoryFixture::repository_root();
    let bake = root.read("preflight/docker-bake.hcl")?;
    let common = bake
        .split_once("target \"_preflight-common\" {")
        .and_then(|(_, tail)| tail.split_once("target \"preflight-test\""))
        .context("preflight Bake must define the shared target")?
        .0;
    assert!(
        common.contains("inherits   = [\"_sccache\"]"),
        "preflight targets must inherit the shared sccache secret declaration"
    );

    let dockerfile = root.read("preflight/Dockerfile")?;
    let loom_verify = dockerfile
        .split_once("FROM policy-source AS loom-verify\n")
        .and_then(|(_, tail)| tail.split_once("\nFROM policy-source AS pr-verification"))
        .context("preflight Dockerfile must define the loom-verify stage")?
        .0;
    for secret in [
        "--mount=type=secret,id=sccache_s3_access_key,required=false",
        "--mount=type=secret,id=sccache_s3_secret_key,required=false",
    ] {
        assert!(
            loom_verify.contains(secret),
            "loom-verify compiler RUN must mount the inherited sccache secret: {secret}"
        );
    }
    assert_eq!(
        loom_verify
            .matches("--mount=type=secret,id=sccache_s3_access_key")
            .count(),
        1,
        "loom-verify must use one shared access-key mount for its compiler RUN"
    );
    assert_eq!(
        loom_verify
            .matches("--mount=type=secret,id=sccache_s3_secret_key")
            .count(),
        1,
        "loom-verify must use one shared secret-key mount for its compiler RUN"
    );
    Ok(())
}

impl RepositoryFixture {
    fn assert_hosted_docker_builds_connect_scoped_compiler_cache(&self) -> anyhow::Result<()> {
        let action = self.read(".github/actions/nook-docker-setup/action.yml")?;
        for required in [
            "sccache-access-key",
            "sccache-secret-key",
            "require-sccache",
            "uses: ./.github/actions/nook-cache-connect",
            "isolated-cache-write",
        ] {
            assert!(
                action.contains(required),
                "hosted Docker cache configuration is missing: {required}"
            );
        }
        assert!(!action.contains("cache-redis-password"));
        assert!(!action.contains("hosted_buildkit_only"));
        assert!(!action.contains("cloudflare-client"));
        assert!(!action.contains("ssh -fNT") && !action.contains("CACHE_SSH_PRIVATE_KEY"));

        let cache_action = self.read(".github/actions/nook-cache-connect/action.yml")?;
        assert!(cache_action.contains("using: node24"));
        assert!(cache_action.contains("sccache-access-key"));
        assert!(cache_action.contains("sccache-secret-key"));
        assert!(!cache_action.contains("cloudflare"));
        let cache_action_main = self.read(".github/actions/nook-cache-connect/main.js")?;
        for required in [
            "mode: 0o700",
            "mode: 0o600",
            "delete process.env[\"INPUT_SCCACHE-ACCESS-KEY\"]",
            "delete process.env[\"INPUT_SCCACHE-SECRET-KEY\"]",
            "SCCACHE_S3_ACCESS_KEY_FILE",
            "SCCACHE_S3_SECRET_KEY_FILE",
            "SCCACHE_S3_RW_MODE=READ_WRITE",
            "NOOK_SCCACHE_BACKEND=direct_compile",
            "NOOK_SCCACHE_BACKEND=remote",
            "NOOK_SCCACHE_BACKEND_REASON=persistent_s3_service",
            "persistent_credential_available",
            "credentials_unavailable",
            "SCCACHE_OPTIONAL=1",
        ] {
            assert!(
                cache_action_main.contains(required),
                "cache credential action is missing: {required}"
            );
        }
        assert!(!cache_action_main.contains("console."));
        assert!(!cache_action_main.contains("shell: true"));
        assert!(!cache_action_main.contains("process.stdout.write"));
        assert!(!cache_action_main.contains("spawnSync"));
        assert!(!cache_action_main.contains("cloudflare"));
        assert!(!cache_action_main.contains("REDIS"));
        Ok(())
    }
}

impl RepositoryFixture {
    #[expect(
        clippy::too_many_lines,
        reason = "one credential contract verifies every hosted workflow"
    )]
    fn assert_workflows_scope_cache_credentials(&self) -> anyhow::Result<()> {
        for path in [
            ".github/workflows/e2e-pr.yml",
            ".github/workflows/release.yml",
            ".github/workflows/rust-dependency-updates.yml",
        ] {
            let workflow = self.read(path)?;
            for secret in [
                "NOOK_SCCACHE_ACCESS_KEY",
                "NOOK_SCCACHE_SECRET_KEY",
                "NOOK_CACHE_REDIS_PASSWORD",
                "NOOK_CLOUDFLARE_ACCESS",
            ] {
                assert!(
                    !workflow.contains(secret),
                    "untrusted or arbitrary-ref workflow {path} must not receive {secret}"
                );
            }
        }

        let main = self.read(".github/workflows/main.yml")?;
        assert!(
            main.matches("NOOK_SCCACHE_ACCESS_KEY").count() == 3
                && main.matches("NOOK_SCCACHE_SECRET_KEY").count() == 3
                && !main.contains("NOOK_CACHE_REDIS_PASSWORD"),
            "Main native, WASM/web, and portable-proof compiler jobs must populate SeaweedFS compiler objects"
        );
        assert!(!main.contains("NOOK_CLOUDFLARE_ACCESS"));

        let pr = self.read(".github/workflows/pr.yml")?;
        let pr_docker_setups = pr
            .matches("uses: ./.github/actions/nook-docker-setup")
            .count();
        let compiler_credentials = [
            "NOOK_SCCACHE_ACCESS_KEY",
            "NOOK_SCCACHE_SECRET_KEY",
            "NOOK_SCCACHE_ENDPOINT",
            "NOOK_SCCACHE_BUCKET",
        ];
        let repository_policy = self.read(".github/workflows/repository-policy.yml")?;
        let trusted_host = repository_policy
            .split_once("      - name: Connect trusted host compiler cache")
            .and_then(|(_, tail)| tail.split_once("      - run: task tooling:static"))
            .map(|(trusted, _)| trusted)
            .context("repository policy host tooling must configure its compiler cache")?;
        for required in [
            "uses: ./.github/actions/nook-cache-connect",
            "sccache-access-key: ${{ secrets.NOOK_SCCACHE_ACCESS_KEY }}",
            "sccache-secret-key: ${{ secrets.NOOK_SCCACHE_SECRET_KEY }}",
            "test \"${NOOK_SCCACHE_BACKEND:-}\" = remote",
            "test \"${SCCACHE_S3_RW_MODE:-}\" = READ_WRITE",
        ] {
            assert!(
                trusted_host.contains(required),
                "trusted host compiler cache must enforce {required}"
            );
        }
        let trusted_policy = repository_policy
            .split_once("      - name: Connect private ARC BuildKit")
            .and_then(|(_, tail)| {
                tail.split_once("      - name: Setup secret-free hosted BuildKit")
            })
            .map(|(trusted, _)| trusted)
            .context("repository policy must keep trusted and untrusted setup branches")?;
        for credential in compiler_credentials {
            assert!(
                trusted_policy.contains(credential),
                "trusted repository policy must receive {credential}"
            );
        }
        for input in [
            "sccache-access-key: ${{ secrets.NOOK_SCCACHE_ACCESS_KEY }}",
            "sccache-secret-key: ${{ secrets.NOOK_SCCACHE_SECRET_KEY }}",
            "sccache-endpoint: ${{ secrets.NOOK_SCCACHE_ENDPOINT }}",
            "sccache-bucket: ${{ secrets.NOOK_SCCACHE_BUCKET }}",
        ] {
            assert!(
                trusted_policy.contains(input),
                "trusted repository policy must pass the complete SCCache credential tuple: {input}"
            );
        }
        let e2e_pr = self.read(".github/workflows/e2e-pr.yml")?;
        assert!(
            !e2e_pr.contains("NOOK_SCCACHE_") && !e2e_pr.contains("sccache-access-key:"),
            "arbitrary-ref e2e must remain secret-free"
        );
        for (job, next) in [
            ("scope", "prepare"),
            ("browser", "validation"),
            ("validation", "end"),
        ] {
            let body = pr
                .split_once(&format!("  {job}:\n"))
                .context("non-compiler PR job must exist")?
                .1;
            let boundary = format!("\n  {next}:\n");
            let body = body.split_once(&boundary).map_or(body, |(job, _)| job);
            for credential in compiler_credentials {
                assert!(
                    !body.contains(credential),
                    "{job} must not receive {credential}"
                );
            }
        }
        assert_eq!(
            pr_docker_setups, 2,
            "artifact and verification jobs own compiler work"
        );
        for credential in compiler_credentials {
            assert_eq!(
                pr.matches(credential).count(),
                2,
                "only the trusted PR artifact and verification jobs may receive {credential}"
            );
        }
        assert_eq!(
            pr.matches("require-sccache: \"true\"").count(),
            2,
            "every trusted PR compiler job must require writable sccache"
        );
        assert_eq!(
            pr.matches("isolated-cache-write: \"true\"").count(),
            0,
            "PR validation must not export registry cache"
        );
        assert!(!pr.contains("NOOK_CACHE_REDIS_PASSWORD"));

        let ecosystem = self.read(".github/workflows/rust-ecosystem-checks.yml")?;
        let ecosystem_docker_setups = ecosystem
            .matches("uses: ./.github/actions/nook-docker-setup")
            .count();
        assert_eq!(
            ecosystem.matches("NOOK_SCCACHE_ACCESS_KEY").count(),
            ecosystem_docker_setups,
            "Rust ecosystem Docker jobs must mount SeaweedFS sccache"
        );
        assert!(ecosystem.contains("isolated-cache-write: ${{ inputs.isolated_cache_write }}"));
        let ecosystem_entry = self.read(".github/workflows/ci.yml")?;
        assert!(ecosystem_entry.contains(
            "isolated_cache_write: ${{ github.event_name == 'pull_request' && 'true' || 'false' }}"
        ));

        let remote = self.read(".github/workflows/remote.yml")?;
        let remote_compiler_jobs = [
            ("task batch", "\n  batch:\n", "\n  pages-preview:\n"),
            (
                "web verification",
                "\n  web-verify:\n",
                "\n  web-e2e-image:\n",
            ),
            ("browser image", "\n  web-e2e-image:\n", "\n  web-e2e:\n"),
        ];
        let remote_compiler_credentials = [
            "NOOK_SCCACHE_ACCESS_KEY",
            "NOOK_SCCACHE_SECRET_KEY",
            "NOOK_SCCACHE_BUCKET",
            "NOOK_SCCACHE_ENDPOINT",
        ];
        assert!(remote.contains("on:\n  workflow_dispatch:") && !remote.contains("pull_request:"));
        for &(job_name, start, end) in &remote_compiler_jobs {
            let job = remote
                .split_once(start)
                .and_then(|(_, tail)| tail.split_once(end))
                .map(|(job, _)| job)
                .with_context(|| format!("remote workflow must keep the {job_name} job"))?;
            assert!(
                job.contains("uses: ./.github/actions/nook-docker-setup"),
                "trusted remote compiler job {job_name} must own Docker setup"
            );
            assert!(
                job.contains("runs-on:")
                    && job.contains("vars.NOOK_RUNS_ON")
                    && job.contains("'nook-k0s'"),
                "trusted remote compiler job {job_name} must remain on the private ARC pool"
            );
            for credential in remote_compiler_credentials {
                assert!(
                    job.contains(credential),
                    "trusted remote compiler job {job_name} must receive {credential}"
                );
            }
        }
        let pages_preview = remote
            .split_once("\n  pages-preview:\n")
            .and_then(|(_, tail)| tail.split_once("\n  web-verify:\n"))
            .map(|(job, _)| job)
            .context("remote workflow must keep the Pages preview compiler job")?;
        assert!(
            pages_preview
                .contains("runs-on: ${{ vars.NOOK_CONTAINER_RUNS_ON || 'nook-k0s-container' }}"),
            "trusted Pages preview compiler job must remain on its containerized private ARC runner"
        );
        assert!(
            pages_preview.contains("container:\n")
                && pages_preview
                    .contains("image: registry.dev.nokey.sh/library/rust:1.97-trixie@sha256:"),
            "trusted Pages preview compiler job must keep its pinned containerized Rust boundary"
        );
        assert!(
            pages_preview.contains("run: node .github/actions/nook-cache-connect/main.js"),
            "trusted Pages preview compiler job must connect host sccache before compiling"
        );
        for credential in remote_compiler_credentials {
            assert!(
                pages_preview.contains(credential),
                "trusted Pages preview compiler job must receive {credential}"
            );
        }
        assert!(
            pages_preview.contains("cargo install wasm-pack --version 0.15.0")
                && pages_preview.contains("rustup target add wasm32-unknown-unknown"),
            "trusted Pages preview compiler job must keep its host Rust tooling steps"
        );
        assert!(
            pages_preview.contains("name: Preserve preview sccache telemetry")
                && pages_preview.contains("pages-preview-sccache-"),
            "trusted Pages preview compiler job must preserve its sccache telemetry artifact"
        );
        for credential in remote_compiler_credentials {
            assert_eq!(
                remote.matches(credential).count(),
                remote_compiler_jobs.len() + 1,
                "only enumerated trusted remote compiler jobs may receive {credential}"
            );
        }
        assert!(remote.contains("isolated-cache-write: \"true\""));
        Ok(())
    }
}

fn dockerfile_run_instructions(source: &str) -> Vec<String> {
    let mut instructions = Vec::new();
    let mut continued: Option<String> = None;

    for line in source.lines() {
        if let Some(instruction) = continued.as_mut() {
            instruction.push('\n');
            instruction.push_str(line);
            if !line.trim_end().ends_with('\\')
                && let Some(instruction) = continued.take()
            {
                instructions.push(instruction);
            }
            continue;
        }

        let trimmed = line.trim_start();
        if trimmed == "RUN" || trimmed.starts_with("RUN ") {
            if line.trim_end().ends_with('\\') {
                continued = Some(trimmed.to_owned());
            } else {
                instructions.push(trimmed.to_owned());
            }
        }
    }

    if let Some(instruction) = continued {
        instructions.push(instruction);
    }
    instructions
}

const SCCACHE_ACCESS_MOUNT: &str = "--mount=type=secret,id=sccache_s3_access_key,required=false";
const SCCACHE_SECRET_MOUNT: &str = "--mount=type=secret,id=sccache_s3_secret_key,required=false";

fn assert_sccache_mount_pair(run: &str, run_index: usize, path: &str, purpose: &str) {
    assert_eq!(
        run.matches(SCCACHE_ACCESS_MOUNT).count(),
        1,
        "{purpose} RUN #{run_index} in {path} must mount exactly one optional sccache access key"
    );
    assert_eq!(
        run.matches(SCCACHE_SECRET_MOUNT).count(),
        1,
        "{purpose} RUN #{run_index} in {path} must mount exactly one optional sccache secret key"
    );
}

fn assert_sccache_report_mounts(dockerfile: &str, path: &str) {
    let mut report_runs = 0;
    for (run_index, run) in dockerfile_run_instructions(dockerfile).iter().enumerate() {
        if !run.contains("nook-sccache-report ") {
            continue;
        }
        report_runs += 1;
        assert_sccache_mount_pair(run, run_index, path, "reported compiler");
    }

    assert!(
        report_runs > 0,
        "{path} must contain at least one non-replay sccache report RUN"
    );
}

fn assert_dylint_toolchain_install_mounts(dockerfile: &str, path: &str) {
    let runs = dockerfile_run_instructions(dockerfile);
    let mut install_count = 0;
    for (run_index, run) in runs.iter().enumerate() {
        if !run.contains("cargo install cargo-dylint dylint-link") {
            continue;
        }
        install_count += 1;
        assert_sccache_mount_pair(run, run_index, path, "cargo-dylint toolchain install");
    }
    assert_eq!(
        install_count, 1,
        "{path} must contain exactly one cargo-dylint toolchain install RUN"
    );
}

impl RepositoryFixture {
    fn assert_rust_build_cache_boundary(&self) -> anyhow::Result<()> {
        let bake = self.read("nook-app/docker-bake.hcl")?;
        let app_tasks = self.read("nook-app/Taskfile.yml")?;
        let platform_tasks = self.read("nook-app/nook-platform/Taskfile.yml")?;
        let sccache_tasks = format!("{app_tasks}\n{platform_tasks}");
        assert!(
            !bake.contains("SCCACHE_S3_ACCESS_KEY=") && !bake.contains("SCCACHE_S3_SECRET_KEY=")
        );
        assert!(!bake.contains("SCCACHE_REDIS"));
        assert!(
            sccache_tasks.contains("--var SCCACHE_S3_ACCESS_KEY_FILE=$access_file")
                && sccache_tasks.contains("--var SCCACHE_S3_SECRET_KEY_FILE=$secret_file")
                && sccache_tasks.contains("--allow=fs.read=$access_file")
                && sccache_tasks.contains("--allow=fs.read=$secret_file")
                && !sccache_tasks.contains("--set '*.secrets")
                && !sccache_tasks.contains("SCCACHE_REDIS_BAKE_ALLOW"),
            "Bake must receive compiler credentials through stable secret IDs and runner-local files"
        );
        assert!(!sccache_tasks.contains("--build-arg SCCACHE_S3_ACCESS_KEY"));
        assert!(!sccache_tasks.contains("--build-arg SCCACHE_S3_SECRET_KEY"));
        assert!(
            platform_tasks.contains("s3api list-objects-v2 --bucket \"{{.SCCACHE_BUCKET}}\"")
                && platform_tasks.contains("--continuation-token \"$continuation_token\"")
                && platform_tasks.matches("--no-paginate").count() >= 2
                && platform_tasks.contains("Scanned $total_objects compiler-cache objects")
                && platform_tasks.contains("Total Objects: $total_objects")
                && !platform_tasks.contains("tail -n 2"),
            "sccache stats must paginate the full bucket and stream per-page progress"
        );

        let wrapper = self.read("nook-app/nook-platform/docker/sccache-wrapper.sh")?;
        assert!(wrapper.contains("/run/secrets/sccache_s3_access_key"));
        assert!(wrapper.contains("/run/secrets/sccache_s3_secret_key"));
        assert!(wrapper.contains("NOOK_SCCACHE_S3_MODE"));
        assert!(wrapper.contains("SCCACHE_S3_ENABLE_VIRTUAL_HOST_STYLE"));
        assert!(wrapper.contains("exec \"$@\""));
        assert!(wrapper.contains("\"$sccache_binary\" \"$@\""));
        assert!(!wrapper.contains("REDIS"));

        let rust_base = self.read("nook-app/nook-platform/docker/rust/base/Dockerfile")?;
        assert!(rust_base.contains("RUSTC_WRAPPER=/usr/local/bin/nook-sccache"));
        assert!(rust_base.contains("ENV NOOK_SCCACHE_S3_MODE=external"));
        assert!(rust_base.contains("SCCACHE_IGNORE_SERVER_IO_ERROR=1"));

        assert!(!bake.contains("variable \"SCCACHE_S3_MODE\""));
        assert!(!app_tasks.contains("*.args.SCCACHE_"));

        let path = "nook-app/nook-platform/docker/rust/base/Dockerfile";
        let dockerfile = self.read(path)?;
        // Replay-only terminal reads consume the persisted report from a cached
        // compiler layer and intentionally do not receive cache credentials. The
        // mount contract is therefore checked per Dockerfile RUN, not by comparing
        // global counts (mounted compiler RUNs may legitimately omit a report).
        assert_sccache_report_mounts(&dockerfile, path);
        assert!(!dockerfile.contains("ARG SCCACHE_S3_ACCESS_KEY"));
        assert!(!dockerfile.contains("ARG SCCACHE_S3_SECRET_KEY"));

        let nightly_path = "nook-app/nook-platform/docker/rust/ecosystem/nightly/Dockerfile";
        let nightly = self.read(nightly_path)?;
        assert_sccache_report_mounts(&nightly, nightly_path);
        assert_dylint_toolchain_install_mounts(&nightly, nightly_path);
        Ok(())
    }
}

#[cfg(test)]
mod sccache_report_mount_tests {
    use super::{
        assert_dylint_toolchain_install_mounts, assert_sccache_report_mounts,
        dockerfile_run_instructions,
    };

    #[test]
    fn checks_report_mounts_per_run_and_ignores_unreported_compiler_runs() {
        let dockerfile = concat!(
            "FROM base\n",
            "RUN --mount=type=secret,id=sccache_s3_access_key,required=false \\\n",
            "    --mount=type=secret,id=sccache_s3_secret_key,required=false \\\n",
            "    cargo check \\\n",
            "    && nook-sccache-report compiler\n",
            "RUN --mount=type=secret,id=sccache_s3_access_key,required=false \\\n",
            "    --mount=type=secret,id=sccache_s3_secret_key,required=false \\\n",
            "    cargo metadata\n",
            "RUN --mount=type=secret,id=sccache_s3_access_key,required=false \\\n",
            "    --mount=type=secret,id=sccache_s3_secret_key,required=false \\\n",
            "    cargo install cargo-dylint dylint-link --locked\n",
        );

        assert_eq!(dockerfile_run_instructions(dockerfile).len(), 3);
        assert_sccache_report_mounts(dockerfile, "fixture.Dockerfile");
        assert_dylint_toolchain_install_mounts(dockerfile, "fixture.Dockerfile");
    }
}
