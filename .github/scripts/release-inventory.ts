import { checkedSchemaHistory } from './release-schema-history.ts';
import { constants } from 'node:buffer';
import { execFileSync } from 'node:child_process';
import { existsSync, globSync, readFileSync, writeFileSync } from 'node:fs';
import { relative, resolve, sep } from 'node:path';
import { list, object, readObject, text } from './simple-release-catalog.ts';

const workspace = 'nook-app/nook-platform/Cargo.toml';
const web = 'nook-app/nook-web';
export const inventoryFile = 'release-manifest.json';

export function sourceInventory(root: string) {
  const cargo = (args: string[]) =>
    execFileSync('cargo', args, {
      cwd: root,
      encoding: 'utf8',
      maxBuffer: constants.MAX_LENGTH,
    });
  const metadata = object(
    JSON.parse(
      cargo([
        'metadata',
        '--manifest-path',
        workspace,
        '--locked',
        '--no-deps',
        '--format-version',
        '1',
      ]),
    ),
  );
  const members = new Set(list(metadata.workspace_members).map(text));
  const rust = list(metadata.packages)
    .map(object)
    .filter((pkg) => members.has(text(pkg.id)))
    .map((pkg) => ({
      name: text(pkg.name),
      manifest: relative(root, text(pkg.manifest_path)).split(sep).join('/'),
      version: text(pkg.version),
    }))
    .sort((a, b) => (a.manifest < b.manifest ? -1 : 1));
  const manifests = [
    web + '/package.json',
    ...globSync(web + '/*/package.json', {
      cwd: root,
      exclude: [web + '/node_modules'],
    }),
  ]
    .map((file) => file.split(sep).join('/'))
    .sort();
  const webPackages = manifests.map((manifest) => {
    const pkg = readObject(resolve(root, manifest));
    return {
      name: text(pkg.name),
      manifest,
      ...('version' in pkg ? { version: text(pkg.version) } : {}),
    };
  });
  const schemas = object(
    JSON.parse(
      cargo([
        'run',
        '--quiet',
        '--locked',
        '--manifest-path',
        workspace,
        '-p',
        'nook-core',
        '--example',
        'simple_release_schemas',
      ]),
    ),
  );
  for (const value of Object.values(schemas)) {
    const writer = object(value);
    if (
      !Number.isSafeInteger(writer.wireVersion) ||
      Number(writer.wireVersion) < 0
    )
      throw new Error('Expected an unsigned writer wire version');
    checkedSchemaHistory(writer);
  }
  return {
    manifestVersion: 1,
    product: { name: 'Nook', versionSource: 'git-tag' },
    packages: { rust, web: webPackages },
    schemas,
    formatRegistry: readObject(
      resolve(root, 'tools/format-registry/history.json'),
    ),
  };
}

export function syncInventory(root: string, write: boolean): void {
  const contents =
    JSON.stringify(sourceInventory(root), (_key, value: unknown) => value, 2) +
    '\n';
  const file = resolve(root, inventoryFile);
  if (write) writeFileSync(file, contents);
  else if (!existsSync(file) || readFileSync(file, 'utf8') !== contents)
    throw new Error(
      'release-manifest.json differs from its sources. Run task release:manifest:write.',
    );
}

if (import.meta.main) {
  const mode = process.argv[2];
  if (mode !== 'check' && mode !== 'write')
    throw new Error('Expected check or write');
  syncInventory(process.cwd(), mode === 'write');
}
