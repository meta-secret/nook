import {
  PreviousDeploymentKind,
  verifyRetention,
} from './simple-release-retention.ts';

import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { archivedFormat, currentFormat } from './simple-vault-format.ts';
import { publishManifest } from './release-manifest.ts';
import { stagePublishedReaders } from './simple-release-nonproduction.ts';
import { constants } from 'node:buffer';
import { stampPreview } from './simple-release-build.ts';
import { execFileSync } from 'node:child_process';
import {
  cpSync,
  mkdtempSync,
  mkdirSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import {
  ReleaseTag,
  SimpleReleaseArchive,
  stage,
} from './simple-release-archive.ts';
import releaseLink from './simple-release-link-worker.js';
import {
  catalogEntry,
  historicalReader,
  publicationEntry,
  list,
  object,
  readObject,
  writeBaselineRedirects,
} from './simple-release-catalog.ts';

void test('stable releases use readable names; prerelease and build labels preserve exact identity', () => {
  assert.equal(new ReleaseTag('v3.1.2').vanityHost, 'simple-v3-1-2.nokey.sh');
  assert.notEqual(
    new ReleaseTag('v3.1.2-rc.1').vanityHost,
    new ReleaseTag('v3.1.2-rc-1').vanityHost,
  );
  assert.notEqual(
    new ReleaseTag('v3.1.2+test').vanityHost,
    new ReleaseTag('v3.1.2+Test').vanityHost,
  );
  assert.throws(() => new ReleaseTag('../main'));
});

void test('publishable tags match the vault reader’s SemVer grammar and baseline', () => {
  for (const invalid of [
    'v3.01.0',
    'v03.1.0',
    'v3.1.00',
    'v3.1.0-rc.01',
    'v3.1.0-00',
    'v3.1.0-rc..1',
    'v3.0.1-rc.1',
    'v2.9.9',
    'v18446744073709551616.1.0',
    'v3.2.1+',
  ]) {
    assert.throws(() => new ReleaseTag(invalid), invalid);
  }
  for (const valid of [
    'v3.1.0-rc.0',
    'v3.1.0-01a',
    'v3.1.0-rc--01.-',
    'v3.1.0--',
    'v3.0.1+01.build-7',
    'v18446744073709551615.1.0',
  ]) {
    assert.equal(new ReleaseTag(valid).value, valid);
  }
});

void test('the release host only redirects to its pinned path on the enrolled origin', async () => {
  const host = 'simple-v3-1-0.nokey.sh';
  const catalog = { [host]: '/releases/v3.1.0/' };
  const env = {
    ASSETS: {
      fetch() {
        return Promise.resolve(Response.json(catalog));
      },
    },
  };
  const response = await releaseLink.fetch(
    new Request(`https://${host}/identity/keys?item=123`),
    env,
  );
  assert.equal(response.status, 302);
  assert.equal(
    response.headers.get('location'),
    'https://simple.nokey.sh/releases/v3.1.0/identity/keys?item=123',
  );
  assert.equal(
    (await releaseLink.fetch(new Request('https://unknown.nokey.sh/'), env))
      .status,
    404,
  );
  assert.equal(
    (
      await releaseLink.fetch(
        new Request(`https://${host}/`, { method: 'POST' }),
        env,
      )
    ).status,
    405,
  );
});

void test('baseline redirects take precedence over an existing Pages fallback and survive restaging', () => {
  const dist = mkdtempSync(join(tmpdir(), 'simple-preview-redirects-'));
  try {
    const file = join(dist, '_redirects');
    writeFileSync(file, '/* /index.html 200\n');
    writeBaselineRedirects(dist);
    writeBaselineRedirects(dist);
    assert.equal(
      readFileSync(file, 'utf8'),
      '/releases/v3.0.1 /simple/ 302\n/releases/v3.0.1/* /simple/:splat 302\n/* /index.html 200\n',
    );
  } finally {
    rmSync(dist, { recursive: true });
  }
});

function fixtureSchema(format: unknown, version: string) {
  return {
    format,
    version,
    changes: [
      {
        version,
        summary: 'Read the local fixture format.',
        enumChanges: [
          {
            operation: 'observed',
            enumType: 'Fixture',
            variants: ['Value'],
            behavior: 'Read the fixture value.',
          },
        ],
      },
    ],
  };
}

function fixtureCapabilities(lineage: readonly string[]) {
  return {
    schemaVersion: 1,
    direct: lineage.at(-1),
    migrationSources: lineage.slice(0, -1),
    readerProfile: 'fixture-reader-v1',
  };
}

function fixtureFormat(
  directory: string,
  wasm: string,
  vaultFormatLineage: readonly string[],
  vaultSchema: Record<string, unknown> | false = fixtureSchema(
    vaultFormatLineage.at(-1),
    '1.2.3',
  ),
  vaultCapabilities: unknown = fixtureCapabilities(vaultFormatLineage),
): string {
  const wasmAsset = 'assets/nook_wasm_bg-fixture.wasm';
  mkdirSync(join(directory, 'assets'), { recursive: true });
  writeFileSync(join(directory, wasmAsset), wasm);
  const report = JSON.stringify({
    wasmAsset,
    wasmSha256: createHash('sha256').update(wasm).digest('hex'),
    vaultFormatLineage,
    ...(vaultSchema ? { vaultSchema } : {}),
    ...(vaultCapabilities ? { vaultCapabilities } : {}),
  });
  writeFileSync(join(directory, 'simple-vault-format.json'), report);
  return `<meta name="nook-vault-format" content="${createHash('sha256').update(report).digest('hex')}">`;
}

void test('schema SemVer is independent of its generation and optional only for historical input', (context) => {
  const directory = mkdtempSync(join(tmpdir(), 'nook-schema-report-'));
  context.after(() => rmSync(directory, { recursive: true, force: true }));
  const lineage = ['baseline'];
  const read = (vaultSchema: Record<string, unknown> | false) =>
    fixtureFormat(
      directory,
      'built wasm',
      lineage,
      vaultSchema,
      vaultSchema && 'changes' in vaultSchema
        ? fixtureCapabilities(lineage)
        : false,
    );
  const historical = read(false);
  assert.deepEqual(archivedFormat(directory, historical), {
    vaultFormatLineage: lineage,
  });
  assert.throws(
    () => currentFormat(directory, historical),
    /requires its compiled vault schema/,
  );
  const olderSchema = { format: 'baseline', version: '1.0.0' };
  const withoutHistory = read(olderSchema);
  assert.deepEqual(archivedFormat(directory, withoutHistory), {
    vaultFormatLineage: lineage,
    vaultSchema: olderSchema,
  });
  assert.throws(
    () => currentFormat(directory, withoutHistory),
    /requires its compiled vault schema/,
  );
  for (const version of ['0.9.0', '1.0.0', '1.1.0-rc.2+test']) {
    const schema = fixtureSchema('baseline', version);
    assert.deepEqual(currentFormat(directory, read(schema)), {
      vaultFormatLineage: lineage,
      vaultSchema: schema,
      vaultCapabilities: fixtureCapabilities(lineage),
    });
  }
  // An old archive can expose opaque capability metadata outside this publisher's vocabulary.
  const measuredSchema = fixtureSchema('baseline', '1.0.0');
  const opaque = fixtureFormat(
    directory,
    'built wasm',
    lineage,
    measuredSchema,
    'unknown-capability',
  );
  assert.deepEqual(archivedFormat(directory, opaque), {
    vaultFormatLineage: lineage,
    vaultSchema: measuredSchema,
  });
  assert.throws(() => currentFormat(directory, opaque), /reader capabilities/);
  const notes = ['1.2.0', '1.1.0', '1.0.0', '0.9.0'].map((version) => ({
    version,
    summary: 'Describe the tested change.',
    enumChanges: [
      {
        operation: 'changed',
        enumType: 'Format',
        variants: ['Entry'],
        before: 'Writes legacy entry.',
        after: 'Writes current entry.',
      },
    ],
  }));
  const schema = { format: 'baseline', version: '1.2.0', changes: notes };
  assert.deepEqual(currentFormat(directory, read(schema)).vaultSchema, schema);
  for (const changes of [
    [],
    notes.slice(1),
    [...notes, ...notes],
    [notes[0], notes[0]],
    [{ ...notes[0], summary: ' ' }],
    [{ ...notes[0], enumChanges: 'wrong' }],
  ]) {
    assert.throws(() => currentFormat(directory, read({ ...schema, changes })));
  }
  for (const version of ['v1.0.0', '1.0', '01.0.0', '1.0.0-rc.01', '1.0.0\n']) {
    assert.throws(
      () => currentFormat(directory, read(fixtureSchema('baseline', version))),
      /semantic version/,
    );
  }
  assert.throws(
    () =>
      currentFormat(directory, read({ format: 'isolated', version: '1.0.0' })),
    /Invalid compiled vault schema/,
  );
});

void test('preview stamps the running shell and native chooser without changing archived applications', () => {
  const directory = mkdtempSync(join(tmpdir(), 'simple-build-label-'));
  const shell =
    '<script type="application/json" id="nook-release-build">{}</script>';
  const sha = 'abcd'.repeat(10);
  try {
    for (const route of ['', 'releases', 'simple', 'releases/v3.2.0']) {
      mkdirSync(join(directory, route), { recursive: true });
      writeFileSync(join(directory, route, 'index.html'), shell);
    }
    writeFileSync(
      join(directory, 'index.html'),
      shell + fixtureFormat(directory, 'preview wasm', ['baseline']),
    );
    stampPreview(directory, sha, '1867', 'v3.2.0');
    const metadata = {
      channel: 'preview',
      commit: sha,
      preview: '1867',
      baseTag: 'v3.2.0',
    };
    assert.deepEqual(readObject(join(directory, 'release.json')), metadata);
    for (const route of ['', 'releases'])
      assert.ok(
        readFileSync(join(directory, route, 'index.html'), 'utf8').includes(
          JSON.stringify(metadata),
        ),
      );
    for (const route of ['simple', 'releases/v3.2.0'])
      assert.equal(
        readFileSync(join(directory, route, 'index.html'), 'utf8'),
        shell,
      );
    assert.throws(() => stampPreview(directory, 'main', '1867', 'v3.2.0'));
    assert.throws(() => stampPreview(directory, sha, '<script>', 'v3.2.0'));
  } finally {
    rmSync(directory, { recursive: true });
  }
});

class ArchiveFixture {
  readonly directory: string;
  constructor(directory: string) {
    this.directory = directory;
  }
  readonly cache = resolve('.nook/simple-archives');
  readonly dist = resolve('dist');
  readonly baseline = new ReleaseTag('v3.0.1');
  readonly active = new ReleaseTag('v4.0.0-rc.1');
  readonly older = new ReleaseTag('v3.1.0');

  setup(source: string): void {
    mkdirSync(this.cache, { recursive: true });
    mkdirSync(this.dist);
    for (const file of [
      'release-manifest.json',
      '.github/scripts/simple-release-link-worker.js',
      'nook-app/nook-platform/nook-app-common/locales/en.json',
      'nook-app/nook-platform/nook-app-common/locales/ru.json',
    ])
      cpSync(join(source, file), file);
    execFileSync('git', ['init', '--quiet']);
    execFileSync('git', ['add', 'release-manifest.json']);
    execFileSync('git', [
      '-c',
      'user.name=Fixture',
      '-c',
      'user.email=fixture@example.invalid',
      'commit',
      '--quiet',
      '-m',
      'Fixture',
    ]);
    for (const tag of [this.baseline, this.older, this.active])
      execFileSync('git', ['tag', tag.value]);
    this.writeSite(this.baseline, join(this.dist, 'simple'));
    this.writeSite(this.active, this.dist);
    mkdirSync('infra/release-history/v3.0.1', { recursive: true });
    writeFileSync(
      'infra/release-history/v3.0.1/format.json',
      JSON.stringify({
        tag: this.baseline.value,
        commit: this.baseline.commit(),
        releasedAt: '2026-12-05T22:26:15Z',
        vaultFormatLineage: ['baseline'],
      }),
    );
    writeFileSync(
      'infra/release-history/v3.0.1/site.sha256',
      'Baseline fixture',
    );
  }

  writeSite(
    tag: ReleaseTag,
    target: string,
    lineage: readonly string[] = ['baseline'],
  ): void {
    mkdirSync(join(target, 'assets'), { recursive: true });
    const marker = fixtureFormat(target, tag.value, lineage);
    mkdirSync(join(target, 'releases'), { recursive: true });
    for (const alias of ['index', 'ru'])
      writeFileSync(
        join(target, 'releases', alias + '.html'),
        'native chooser ' + tag.value,
      );
    writeFileSync(
      join(target, 'index.html'),
      `<meta name="nook-app-kind" content="simple">${marker}<link href="./assets/nook_wasm_bg-fixture.wasm">`,
    );
    writeFileSync(
      join(target, 'release.json'),
      JSON.stringify({
        tag: tag.value,
        commit: tag.commit(),
        released_at: '2026-12-05T22:25:32Z',
      }),
    );
  }

  pack(tag: ReleaseTag, lineage: readonly string[] = ['baseline']): string {
    const site = join(this.directory, tag.value);
    this.writeSite(tag, site, lineage);
    this.compress(tag, site);
    return site;
  }

  compress(tag: ReleaseTag, site: string): void {
    execFileSync('tar', [
      '-czf',
      join(this.cache, tag.value + '.tar.gz'),
      '-C',
      site,
      '.',
    ]);
  }
}

void test('stage restores pinned bytes for every retained tag and keeps the baseline on its historical mount', (context) => {
  const source = process.cwd();
  const directory = mkdtempSync(join(tmpdir(), 'simple-release-'));
  process.chdir(directory);
  context.after(() => {
    process.chdir(source);
    rmSync(directory, { recursive: true, force: true });
  });
  const fixture = new ArchiveFixture(directory);
  fixture.setup(source);
  fixture.pack(fixture.older);
  fixture.pack(fixture.active, ['baseline', 'isolated']);
  const patches = Array.from(
    { length: 12 },
    (_, index) => new ReleaseTag('v3.1.' + (index + 1)),
  );
  for (const patch of patches) {
    execFileSync('git', ['tag', patch.value]);
    fixture.pack(patch, ['baseline']);
  }
  // All fixture tags are lightweight; the patch was published long after its source.
  const publications = {
    [fixture.older.value]: '2027-01-20T01:00:00Z',
    [fixture.active.value]: 'draft',
  };
  writeFileSync(
    join(fixture.cache, 'publications.json'),
    JSON.stringify(publications),
  );
  const archive = new SimpleReleaseArchive(fixture.dist, fixture.cache);
  stage(archive, fixture.active);
  const catalog = list(
    readObject(join(fixture.dist, 'releases/index.json')).releases,
  ).map(catalogEntry);
  assert.equal(catalog.length, patches.length + 3);
  for (const patch of patches)
    assert.deepEqual(
      catalog.find((row) => row.tag === patch.value)?.vaultFormatLineage,
      ['baseline'],
    );
  assert.deepEqual(
    catalog.find((entry) => entry.tag === fixture.active.value)
      ?.vaultFormatLineage,
    ['baseline', 'isolated'],
  );
  assert.deepEqual(
    catalog.find((entry) => entry.tag === fixture.older.value)
      ?.vaultFormatLineage,
    ['baseline'],
  );
  const current = catalog.find((entry) => entry.tag === fixture.active.value);
  assert.deepEqual(
    current?.vaultCapabilities,
    fixtureCapabilities(['baseline', 'isolated']),
  );
  assert.deepEqual(
    catalog.find((entry) => entry.tag === fixture.older.value)
      ?.vaultCapabilities,
    fixtureCapabilities(['baseline']),
  );
  assert.ok(current?.publicationPending);
  assert.ok(!('releasedAt' in current));
  assert.equal(
    catalog.find((entry) => entry.tag === fixture.older.value)?.releasedAt,
    '2027-01-20T01:00:00Z',
  );
  assert.equal(
    catalog.find((entry) => entry.tag === fixture.baseline.value)?.releasedAt,
    '2026-12-05T22:26:15Z',
  );
  for (const patch of patches) {
    const row = catalog.find((entry) => entry.tag === patch.value);
    assert.ok(row && !('releasedAt' in row) && !('publicationPending' in row));
  }
  assert.equal(
    readFileSync(join(fixture.dist, 'releases/index.html'), 'utf8'),
    'native chooser ' + fixture.active.value,
  );
  for (const tag of [fixture.active, fixture.older]) {
    for (const [file, target] of [
      ['index', '/releases/'],
      ['ru', '/releases/ru'],
    ]) {
      const alias = readFileSync(
        join(fixture.dist, 'releases', tag.value, 'releases', file + '.html'),
        'utf8',
      );
      assert.ok(alias.includes('content="0;url=' + target + '"'));
      assert.ok(!alias.includes('<script'));
    }
    const mountedShell = readFileSync(
      join(fixture.dist, 'releases', tag.value, 'index.html'),
      'utf8',
    );
    assert.ok(
      mountedShell.includes(
        'src="' + tag.path + 'archived-chooser-navigation.js"',
      ),
    );
    assert.ok(
      mountedShell.includes('data-nook-archive-tag="' + tag.value + '"'),
    );
    assert.equal(
      readFileSync(
        join(
          fixture.dist,
          'releases',
          tag.value,
          'assets/nook_wasm_bg-fixture.wasm',
        ),
        'utf8',
      ),
      tag.value,
    );
    assert.equal(
      catalog.find((entry) => entry.tag === tag.value)?.path,
      tag.path,
    );
  }
  const aliases = readObject('.nook/simple-release-links/hosts.json');
  assert.equal(aliases[fixture.baseline.vanityHost], '/simple/');
  assert.equal(aliases[fixture.older.vanityHost], fixture.older.path);
  assert.doesNotMatch(
    readFileSync(join(fixture.dist, 'releases/404.html'), 'utf8'),
    /<script/i,
  );
});

void test('the release asset binds the tagged inventory to the tested WASM independently of package versions', (context) => {
  const source = process.cwd();
  const directory = mkdtempSync(join(tmpdir(), 'nook-release-manifest-'));
  process.chdir(directory);
  context.after(() => {
    process.chdir(source);
    rmSync(directory, { recursive: true, force: true });
  });
  const fixture = new ArchiveFixture(directory);
  fixture.setup(source);
  const inventory = readObject('release-manifest.json');
  execFileSync('git', [
    '-c',
    'user.name=Fixture',
    '-c',
    'user.email=fixture@example.invalid',
    'commit',
    '--allow-empty',
    '-qm',
    'Release',
  ]);
  const tag = new ReleaseTag('v4.3.2');
  execFileSync('git', ['tag', tag.value]);
  const sha = tag.commit();
  const dist = 'nook-app/nook-web/nook-vault-simple/dist';
  fixture.writeSite(tag, dist, ['baseline', 'isolated']);
  // A changed working copy after tagging cannot change the release inventory.
  writeFileSync('release-manifest.json', '{}');
  publishManifest(tag.value, sha);
  const output = join(dist, 'release-manifest.json');
  const bytes = readFileSync(output);
  assert.deepEqual(readObject(output), {
    ...inventory,
    product: {
      name: 'Nook',
      versionSource: 'git-tag',
      tag: tag.value,
      commit: sha,
    },
    simple: {
      vaultFormatLineage: ['baseline', 'isolated'],
      vaultSchema: fixtureSchema('isolated', '1.2.3'),
      vaultCapabilities: fixtureCapabilities(['baseline', 'isolated']),
    },
  });
  const productMajor = new ReleaseTag('v5.0.0');
  execFileSync('git', ['tag', productMajor.value]);
  fixture.writeSite(productMajor, dist, ['baseline', 'isolated']);
  publishManifest(productMajor.value, sha);
  const otherProduct = readObject(output);
  assert.deepEqual(otherProduct.schemas, inventory.schemas);
  assert.deepEqual(
    otherProduct.simple,
    object(JSON.parse(bytes.toString('utf8'))).simple,
  );
  assert.equal(object(otherProduct.product).tag, productMajor.value);
  fixture.writeSite(tag, dist, ['baseline', 'isolated']);
  publishManifest(tag.value, sha);
  assert.deepEqual(readFileSync(output), bytes);
  assert.throws(
    () => publishManifest(tag.value, fixture.older.commit()),
    /checkout differ/,
  );
  assert.throws(
    () => publishManifest(fixture.older.value, sha),
    /checkout differ/,
  );
  writeFileSync(
    join(dist, 'assets/nook_wasm_bg-fixture.wasm'),
    'different WASM',
  );
  assert.throws(
    () => publishManifest(tag.value, sha),
    /does not match its compiled WASM/,
  );
  fixture.writeSite(fixture.older, dist);
  assert.throws(
    () => publishManifest(tag.value, sha),
    /Simple build does not match/,
  );
});

void test('release pack verifies both the compiled WASM and format report before publication', (context) => {
  const source = process.cwd();
  const directory = mkdtempSync(join(tmpdir(), 'simple-format-'));
  process.chdir(directory);
  context.after(() => {
    process.chdir(source);
    rmSync(directory, { recursive: true, force: true });
  });
  const fixture = new ArchiveFixture(directory);
  fixture.setup(source);
  const site = join(directory, 'verified');
  fixture.writeSite(fixture.active, site);
  const archive = new SimpleReleaseArchive(site, fixture.cache);
  writeFileSync(
    join(site, 'assets/nook_wasm_bg-fixture.wasm'),
    'different WASM',
  );
  assert.throws(
    () => archive.pack(fixture.active),
    /does not match its compiled WASM/,
  );
  fixture.writeSite(fixture.active, site);
  const report = readObject(join(site, 'simple-vault-format.json'));
  writeFileSync(
    join(site, 'simple-vault-format.json'),
    JSON.stringify({ ...report, vaultFormatLineage: ['baseline', 'isolated'] }),
  );
  assert.throws(() => archive.pack(fixture.active), /format report disagree/);
  rmSync(join(site, 'simple-vault-format.json'));
  writeFileSync(
    join(site, 'index.html'),
    '<meta name="nook-app-kind" content="simple">',
  );
  assert.throws(() => archive.pack(fixture.active));
  // Earlier published archives remain available without claiming a storage format.
  writeFileSync(
    join(site, 'release.json'),
    JSON.stringify({
      tag: fixture.older.value,
      commit: fixture.older.commit(),
    }),
  );
  fixture.compress(fixture.older, site);
  assert.ok(!('vaultFormatLineage' in archive.unpack(fixture.older)));
});

void test('a repeat deployment records GitHub publication after draft capture', () => {
  const release = {
    tag: 'v3.1.1',
    commit: 'a'.repeat(40),
    path: '/releases/v3.1.1/',
  };
  const draft = publicationEntry(
    release,
    { [release.tag]: 'draft' },
    release.tag,
  );
  assert.equal(draft.publicationPending, true);
  assert.ok(!('releasedAt' in draft));
  const observed = { [release.tag]: '2027-01-31T22:00:00Z' };
  const published = publicationEntry(release, observed, release.tag);
  assert.equal(published.releasedAt, observed[release.tag]);
  assert.ok(!('publicationPending' in published));
  assert.deepEqual(publicationEntry(release, observed, 'v3.2.0'), published);
  assert.throws(() =>
    publicationEntry(
      release,
      { [release.tag]: '2027-02-30T00:00:00Z' },
      release.tag,
    ),
  );
  assert.throws(() =>
    publicationEntry(release, { [release.tag]: 'draft' }, 'v3.2.0'),
  );
});

void test('mislabeled releases and links cannot enter the deployed archive', (context) => {
  const source = process.cwd();
  const directory = mkdtempSync(join(tmpdir(), 'simple-archive-'));
  process.chdir(directory);
  context.after(() => {
    process.chdir(source);
    rmSync(directory, { recursive: true, force: true });
  });
  const fixture = new ArchiveFixture(directory);
  fixture.setup(source);
  const site = fixture.pack(fixture.older);
  const archive = new SimpleReleaseArchive(fixture.dist, fixture.cache);
  mkdirSync(join(fixture.dist, 'releases'), { recursive: true });
  fixture.compress(fixture.active, site);
  assert.throws(
    () => archive.unpack(fixture.active),
    /identity does not match/,
  );
  writeFileSync(join(site, 'releases/index.json'), '{}');
  fixture.compress(fixture.older, site);
  assert.throws(
    () => archive.unpack(fixture.older),
    /Unsupported Simple archive member/,
  );
  rmSync(join(site, 'releases/index.json'));
  symlinkSync('index.html', join(site, 'linked'));
  fixture.compress(fixture.older, site);
  assert.throws(() => archive.unpack(fixture.older), /Unsupported file type/);
});

void test(
  'the production packer yields identical archive bytes for repeated release packaging',
  {
    skip:
      !execFileSync('tar', ['--version'], { encoding: 'utf8' }).includes(
        'GNU tar',
      ) && 'release Pod uses GNU tar',
  },
  (context) => {
    const source = process.cwd();
    const directory = mkdtempSync(join(tmpdir(), 'simple-pack-'));
    process.chdir(directory);
    context.after(() => {
      process.chdir(source);
      rmSync(directory, { recursive: true, force: true });
    });
    const fixture = new ArchiveFixture(directory);
    fixture.setup(source);
    const site = join(directory, 'nook-app/nook-web/nook-vault-simple/dist');
    fixture.writeSite(fixture.active, site);
    publishManifest(fixture.active.value, fixture.active.commit());
    const uploadSource = readFileSync(join(site, 'release-manifest.json'));
    const archive = new SimpleReleaseArchive(site, fixture.cache);
    archive.pack(fixture.active);
    const saved = join(fixture.cache, fixture.active.value + '.tar.gz');
    const bytes = readFileSync(saved);
    assert.equal(bytes.readUInt32LE(4), 0, 'gzip must omit the packaging time');
    fixture.writeSite(fixture.active, site);
    archive.pack(fixture.active);
    assert.deepEqual(readFileSync(saved), bytes);
    const bundled = execFileSync(
      'tar',
      ['-xOzf', saved, './release-manifest.json'],
      {
        maxBuffer: constants.MAX_LENGTH,
      },
    );
    assert.deepEqual(bundled, uploadSource);
    assert.equal(
      createHash('sha256').update(bundled).digest('hex'),
      createHash('sha256').update(uploadSource).digest('hex'),
    );
    const released = object(JSON.parse(bundled.toString('utf8')));
    const sourceRegistry = readObject(
      join(source, 'tools/format-registry/history.json'),
    );
    assert.ok(list(sourceRegistry.objects).length > 0);
    assert.deepEqual(released.formatRegistry, sourceRegistry);
    assert.deepEqual(released.product, {
      name: 'Nook',
      versionSource: 'git-tag',
      tag: fixture.active.value,
      commit: fixture.active.commit(),
    });
    const measured = archive.unpack(fixture.active);
    assert.deepEqual(measured.vaultCapabilityEvidence, {
      tag: fixture.active.value,
      commit: fixture.active.commit(),
      path: fixture.active.path,
      sourceSha256: createHash('sha256').update(bytes).digest('hex'),
    });
    const manifestFile = join(site, 'release-manifest.json');
    const original = readObject(manifestFile);
    const measuredSimple = object(original.simple);
    writeFileSync(
      manifestFile,
      JSON.stringify({
        ...original,
        simple: {
          ...measuredSimple,
          vaultCapabilities: {
            ...object(measuredSimple.vaultCapabilities),
            readerProfile: 'unmeasured',
          },
        },
      }),
    );
    assert.throws(
      () => archive.pack(fixture.active),
      /measured reader disagree/,
    );
    rmSync(manifestFile);
    assert.throws(
      () => archive.pack(fixture.active),
      /measured reader disagree/,
    );
  },
);

void test('only exact archived identities provide a legacy keyring reader profile', () => {
  const row = {
    tag: 'v3.1.0',
    commit: 'effde22148c1c329fbb377b0c5155fbf7c0b2a04',
    path: '/releases/v3.1.0/',
    sourceSha256:
      'ee46365d012ad330715472eeb6da479ee3c84a5aa008960ab3dfa59ecee7a0c7',
  };
  const capability = {
    schemaVersion: 1,
    direct: 'baseline',
    migrationSources: [],
    readerProfile: 'simple-browser-keyring-v1',
  };
  assert.deepEqual(historicalReader(row).vaultCapabilities, capability);
  for (const changed of [
    { ...row, tag: 'v3.1.1' },
    { ...row, path: '/simple/' },
    { ...row, commit: '0'.repeat(40) },
    { ...row, sourceSha256: '0'.repeat(64) },
  ])
    assert.ok(!('vaultCapabilities' in historicalReader(changed)));
  for (const directory of ['v3.0.1', 'development/v3.0.1']) {
    const sourceSha256 = createHash('sha256')
      .update(
        readFileSync('infra/release-history/' + directory + '/site.sha256'),
      )
      .digest('hex');
    assert.deepEqual(
      historicalReader({
        tag: 'v3.0.1',
        commit: '26cd6aac9ffdca3125ac17f1d8fd23314e7588d5',
        path: '/simple/',
        sourceSha256,
      }).vaultCapabilities,
      capability,
    );
  }
});

void test('non-production installs verified release bytes before advertising their measured capabilities', async (context) => {
  const source = process.cwd();
  const temp = mkdtempSync(join(tmpdir(), 'nook-reader-archives-'));
  process.chdir(temp);
  context.after(() => {
    process.chdir(source);
    rmSync(temp, { recursive: true, force: true });
  });
  const fixture = new ArchiveFixture(temp);
  fixture.setup(source);
  const tag = fixture.older;
  fixture.pack(tag, ['baseline', 'isolated']);
  const archive = readFileSync(join(fixture.cache, tag.value + '.tar.gz'));
  const baseline = {
    tag: fixture.baseline.value,
    commit: fixture.baseline.commit(),
    path: '/simple/',
  };
  const row = {
    tag: tag.value,
    commit: tag.commit(),
    path: tag.path,
    sourceSha256: createHash('sha256').update(archive).digest('hex'),
    vaultCapabilities: { readerProfile: 'not-from-the-build' },
  };
  let receipt = row;
  const fetchRelease = (url: string) =>
    Promise.resolve(
      url.endsWith('/index.json')
        ? Response.json({ releases: [baseline, receipt] })
        : new Response(archive),
    );
  await stagePublishedReaders(fixture.dist, baseline, fetchRelease);
  const index = join(fixture.dist, 'releases/index.json');
  const previous = readFileSync(index);
  const rows = list(readObject(index).releases).map(catalogEntry);
  assert.deepEqual(
    rows.find((release) => release.tag === tag.value)?.vaultCapabilities,
    fixtureCapabilities(['baseline', 'isolated']),
  );
  assert.ok(
    !rows.find((release) => release.tag === tag.value)?.vaultCapabilityEvidence,
    'older fixture without its own packaged manifest cannot gain measured-reader provenance',
  );
  assert.equal(
    readObject(join(fixture.dist, 'releases', tag.value, 'release.json'))
      .commit,
    tag.commit(),
  );
  receipt = { ...row, sourceSha256: '0'.repeat(64) };
  await assert.rejects(
    stagePublishedReaders(fixture.dist, baseline, fetchRelease),
    /digest mismatch/,
  );
  receipt = { ...row, path: '/outside/' };
  await assert.rejects(
    stagePublishedReaders(fixture.dist, baseline, fetchRelease),
    /identity/,
  );
  receipt = { ...row, commit: '0'.repeat(40) };
  await assert.rejects(
    stagePublishedReaders(fixture.dist, baseline, fetchRelease),
    /identity/,
  );
  assert.deepEqual(readFileSync(index), previous);
});

void test('activation preserves all published release identities and bytes when tags disappear or move', () => {
  const baseline = {
    tag: 'v3.0.1',
    commit: 'base',
    path: '/simple/',
    sourceSha256: '0'.repeat(64),
  };
  const pinned = {
    tag: 'v3.0.2',
    commit: 'second',
    path: '/releases/v3.0.2/',
    sourceSha256: 'a'.repeat(64),
    vaultCapabilities: fixtureCapabilities(['baseline']),
    releasedAt: '2026-12-06T00:00:00Z',
    vaultFormatLineage: ['baseline'],
  };
  const next = {
    tag: 'v3.0.3',
    commit: 'third',
    path: '/releases/v3.0.3/',
    sourceSha256: 'b'.repeat(64),
  };
  const previous = {
    kind: PreviousDeploymentKind.Catalog as const,
    releases: [baseline, pinned],
  };
  verifyRetention(pinned, previous, [...previous.releases, next]);
  assert.throws(
    () =>
      verifyRetention(pinned, previous, [
        { ...baseline, sourceSha256: 'c'.repeat(64) },
        pinned,
        next,
      ]),
    /omits or changes/,
  );
  assert.throws(
    () => verifyRetention(pinned, previous, [baseline, next]),
    /omits or changes/,
  );
  for (const modified of [
    { ...pinned, commit: 'moved' },
    {
      ...pinned,
      vaultCapabilities: fixtureCapabilities(['baseline', 'isolated']),
    },
    { ...pinned, vaultFormatLineage: ['baseline', 'isolated'] },
    { ...pinned, releasedAt: '2026-12-04T00:00:00Z' },
    { ...pinned, path: '/somewhere/' },
    { ...pinned, sourceSha256: 'c'.repeat(64) },
  ])
    assert.throws(
      () => verifyRetention(pinned, previous, [baseline, modified, next]),
      /omits or changes/,
    );
  assert.throws(
    () => verifyRetention(next, previous, [baseline, pinned, next]),
    /active release/,
  );
  verifyRetention(baseline, { kind: PreviousDeploymentKind.Original }, [
    baseline,
    pinned,
  ]);
  assert.throws(
    () =>
      verifyRetention(pinned, { kind: PreviousDeploymentKind.Original }, [
        baseline,
        pinned,
      ]),
    /after the first cutover/,
  );
});
