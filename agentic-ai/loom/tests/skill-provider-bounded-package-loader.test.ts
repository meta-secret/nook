import { join } from 'node:path';
import { expect, test } from 'bun:test';
import { SkillProviderBoundaryScenario } from './skill-provider-boundary.test.ts';
import { SkillProviderBoundedPackageLoaderScenario } from './skill-provider-bounded-package-loader.ts';

const REPOSITORY_ROOT = join(import.meta.dir, '../../..');

test('leaves direct finite external package loaders unchanged', async () => {
  const path = 'nook-app/nook-web/nook-web-extension/scripts/build.ts';
  const packagePath = 'nook-app/nook-web/nook-web-app/package.json';
  const sources = new Map<string, string>([
    [path, await Bun.file(join(REPOSITORY_ROOT, path)).text()],
    [packagePath, await Bun.file(join(REPOSITORY_ROOT, packagePath)).text()],
  ]);
  const [defaulted1 = ''] = [sources.get(path)];
  const inspection = {
    path,
    roots: new Set<string>(),
    source: defaulted1,
    sources,
  };
  const specialized =
    await SkillProviderBoundedPackageLoaderScenario.specializeBoundedPackageLoaders(
      inspection,
    );
  expect(specialized).toBe(defaulted1);
  const sourceInspection = {
    allowUnprovenComputedDataAccess: true as const,
    filePath: path,
    source: specialized,
  };
  expect(
    await SkillProviderBoundaryScenario.violatesSkillProviderBoundary(
      sourceInspection,
    ),
  ).toBe(false);
});

test('specializes only closed tracked local data modules', async () => {
  const path = 'scripts/load.mjs';
  const modulePath = 'data/messages.js';
  const source = [
    "import { readFile } from 'node:fs/promises';",
    "import { resolve } from 'node:path';",
    "const dataPath = resolve('data/messages.js');",
    'async function load() {',
    "  const data = await readFile(dataPath, 'utf8');",
    "  const url = `data:text/javascript;base64,${Buffer.from(data).toString('base64')}`;",
    '  return await import(url);',
    '}',
  ].join('\n');
  const sources = new Map<string, string>([
    [path, source],
    [modulePath, "export const message = 'Ready';"],
  ]);
  const inspection = {
    path,
    roots: new Set<string>(),
    source,
    sources,
  };
  const specialized =
    await SkillProviderBoundedPackageLoaderScenario.specializeBoundedLocalDataLoaders(
      inspection,
    );
  expect(specialized).toContain("await import('../data/messages.js')");
  const sourceInspection = {
    allowUnprovenComputedDataAccess: true as const,
    filePath: path,
    source: specialized,
  };
  expect(
    await SkillProviderBoundaryScenario.violatesSkillProviderBoundary(
      sourceInspection,
    ),
  ).toBe(false);
});

test('does not specialize escaped, computed, or repository-backed loaders', async () => {
  const base = [
    "import { createRequire } from 'node:module';",
    "import { pathToFileURL } from 'node:url';",
    "const requireFromRoot = createRequire('/repo/package.json');",
    'async function load(specifier: string) {',
    '  const resolved = requireFromRoot.resolve(specifier);',
    '  return import(pathToFileURL(resolved).href);',
    '}',
  ].join('\n');
  for (const tail of [
    'const escaped = load;',
    'await load(computed);',
    "await load('@nook/local');",
  ]) {
    const source = `${base}\n${tail}`;
    const sources = new Map<string, string>([
      ['scripts/load.ts', source],
      ['packages/local/package.json', '{"name":"@nook/local"}'],
    ]);
    const inspection = {
      path: 'scripts/load.ts',
      roots: new Set<string>(),
      source,
      sources,
    };
    expect(
      await SkillProviderBoundedPackageLoaderScenario.specializeBoundedPackageLoaders(
        inspection,
      ),
      tail,
    ).toBe(source);
  }
});

test('specializes only exact source-closed generated artifacts', async () => {
  const path = 'nook-app/nook-web/nook-web-app/scripts/verify-app-isolation.ts';
  const producerPath = 'nook-app/nook-web/nook-web-app/vite.config.ts';
  const envPath = 'nook-app/nook-web/nook-web-app/.env.site';
  const workerPath =
    'nook-app/nook-web/nook-web-app/cloudflare-pages/legacy-route-worker.js';
  const sources = new Map<string, string>();
  for (const sourcePath of [path, producerPath, envPath, workerPath]) {
    sources.set(
      sourcePath,
      sourcePath === path
        ? [
            "import { join } from 'node:path';",
            "import { pathToFileURL } from 'node:url';",
            "const webRoot = '/workspace/nook-app/nook-web';",
            "const siteRoot = join(webRoot, 'nook-web-app/dist/site');",
            "const workerUrl = `${pathToFileURL(join(siteRoot, '_worker.js')).href}?verify=${Date.now()}`;",
            'const pagesWorker = (await import(workerUrl)).default;',
          ].join('\n')
        : await Bun.file(join(REPOSITORY_ROOT, sourcePath)).text(),
    );
  }
  const roots = new Set([producerPath, envPath]);
  const [source = ''] = [sources.get(path)];
  const inspection = { path, roots, source, sources };
  const specialized =
    await SkillProviderBoundedPackageLoaderScenario.specializeProvenGeneratedArtifactLoader(
      inspection,
    );
  expect(specialized).toContain(
    "await import('../cloudflare-pages/legacy-route-worker.js')",
  );

  for (const unsafeSource of [
    source.replace("'_worker.js'", "'_sibling.js'"),
    source.replace('Date.now()', 'callerNonce()'),
  ]) {
    const unsafeInspection = { path, roots, source: unsafeSource, sources };
    expect(
      await SkillProviderBoundedPackageLoaderScenario.specializeProvenGeneratedArtifactLoader(
        unsafeInspection,
      ),
    ).toBe(unsafeSource);
  }
  const unprovenInspection = {
    path,
    roots: new Set([envPath]),
    source,
    sources,
  };
  expect(
    await SkillProviderBoundedPackageLoaderScenario.specializeProvenGeneratedArtifactLoader(
      unprovenInspection,
    ),
  ).toBe(source);
});
