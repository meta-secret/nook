import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { sourceInventory, syncInventory } from './release-inventory.ts';

void test('workspace inheritance, independent project versions and writer changes', (t) => {
  const root = mkdtempSync(join(tmpdir(), 'nook-inventory-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  function put(path: string, contents: string) {
    const file = join(root, path);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, contents);
  }
  const formatRegistry = { schemaVersion: 1, objects: [] };
  put('tools/format-registry/history.json', JSON.stringify(formatRegistry));
  const platform = 'nook-app/nook-platform';
  const workspace = platform + '/Cargo.toml';
  const web = 'nook-app/nook-web';
  put(
    workspace,
    '[workspace]\nmembers=["nook-core", "independent"]\nresolver="3"\n[workspace.package]\nversion="2.0.0"\n',
  );
  put(
    platform + '/nook-core/Cargo.toml',
    '[package]\nname="nook-core"\nversion.workspace=true\nedition="2024"\n',
  );
  put(
    platform + '/independent/Cargo.toml',
    '[package]\nname="independent"\nversion="0.4.1"\nedition="2024"\n',
  );
  put(platform + '/independent/src/lib.rs', '');
  const reporter = platform + '/nook-core/examples/simple_release_schemas.rs';
  function writerReport(version: string) {
    const change = {
      version,
      summary: 'Write an independent test format.',
      enumChanges: [],
    };
    const report = JSON.stringify({
      vaultEvent: { wireVersion: 3, version, changes: [change] },
    });
    put(reporter, 'fn main() { print!("{}", r#"' + report + '"#); }');
  }
  writerReport('3.0.0');
  put(web + '/package.json', '{"name":"surfaces"}');
  put(web + '/simple/package.json', '{"name":"simple","version":"1.2.0"}');
  execFileSync('cargo', ['generate-lockfile', '--manifest-path', workspace], {
    cwd: root,
  });
  syncInventory(root, true);
  syncInventory(root, false);
  const before = sourceInventory(root);
  assert.deepEqual(before.formatRegistry, formatRegistry);
  assert.deepEqual(
    before.packages.rust.map(({ version }) => version),
    ['0.4.1', '2.0.0'],
  );
  assert.deepEqual(before.packages.web, [
    { name: 'surfaces', manifest: web + '/package.json' },
    {
      name: 'simple',
      manifest: web + '/simple/package.json',
      version: '1.2.0',
    },
  ]);
  put(web + '/simple/package.json', '{"name":"simple","version":"1.3.0"}');
  put(web + '/research/package.json', '{"name":"research","version":"0.1.0"}');
  assert.throws(() => syncInventory(root, false), /differs from its sources/);
  const after = sourceInventory(root);
  assert.deepEqual(after.schemas, before.schemas);
  assert.deepEqual(after.packages.rust, before.packages.rust);
  assert.deepEqual(
    after.packages.web.map(({ name }) => name),
    ['surfaces', 'research', 'simple'],
  );
  syncInventory(root, true);
  writerReport('3.1.0');
  assert.throws(() => syncInventory(root, false), /differs from its sources/);
  const bumped = sourceInventory(root);
  assert.deepEqual(bumped.schemas, {
    vaultEvent: {
      wireVersion: 3,
      version: '3.1.0',
      changes: [
        {
          version: '3.1.0',
          summary: 'Write an independent test format.',
          enumChanges: [],
        },
      ],
    },
  });
  assert.deepEqual(bumped.product, before.product);
  assert.deepEqual(bumped.packages, after.packages);
});
