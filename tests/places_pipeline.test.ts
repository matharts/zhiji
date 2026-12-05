import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs, {
  cpSync, existsSync, mkdirSync, mkdtempSync, type PathLike, readFileSync, readdirSync, realpathSync, rmSync, symlinkSync,
  writeFileSync,
} from 'node:fs';
import { createHash } from 'node:crypto';
import { syncBuiltinESMExports } from 'node:module';
import { tmpdir } from 'node:os';
import { basename, dirname, join, relative, resolve, sep } from 'node:path';
import test from 'node:test';
import {
  MAJOR_CITIES_PATH, MANIFEST_PATH, WORLD_PATH, ZONES_PATH, type WorldCatalog, json, readJson, sha256, writeCatalog,
  writeFilesAtomically,
} from '../tools/birthplaces/catalog.ts';
import { nameCoverage } from '../tools/birthplaces/report-name-coverage.ts';
import { rebuild } from '../tools/birthplaces/rebuild-catalog.ts';
import {
  MIGRATION_SNAPSHOTS,
  NAME_SNAPSHOTS,
  nameAuditSnapshots,
  rebuildStages,
  snapshotPath,
} from '../tools/birthplaces/pipeline.ts';

const root = resolve(import.meta.dirname, '..');

/** 递归枚举资源文件，用于比较重建前后的字节内容。 */
function* files(directory: string): Generator<string> {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) yield* files(path);
    else if (entry.isFile()) yield path;
  }
}

/** 只复制重放所需资源，避免测试污染仓库。 */
function fixture() {
  const directory = mkdtempSync(join(tmpdir(), 'zhiji-places-test-'));
  mkdirSync(join(directory, 'assets'), { recursive: true });
  mkdirSync(join(directory, 'tools'), { recursive: true });
  mkdirSync(join(directory, 'tools/birthplaces'), { recursive: true });
  cpSync(join(root, 'assets/data'), join(directory, 'assets/data'), { recursive: true });
  cpSync(join(root, 'assets/manifest.json'), join(directory, 'assets/manifest.json'));
  cpSync(join(root, 'tools/birthplaces/sources'), join(directory, 'tools/birthplaces/sources'), { recursive: true });
  return directory;
}

/** 返回资源和清单的相对路径摘要，失败时也能比较是否发生写入。 */
function hashes(directory: string): Record<string, string> {
  const paths = [...files(join(directory, 'assets/data'))].sort();
  paths.push(join(directory, 'assets/manifest.json'));
  return Object.fromEntries(paths.map(path => [
    relative(directory, path).split(sep).join('/'),
    createHash('sha256').update(readFileSync(path)).digest('hex'),
  ]));
}

test('pipeline snapshots are unique and present', () => {
  const snapshots = nameAuditSnapshots();
  assert.equal(new Set(snapshots).size, snapshots.length);
  const required = [
    ...MIGRATION_SNAPSHOTS.map(snapshotPath),
    ...snapshots,
    snapshotPath('overseas-major-city-selection'),
    snapshotPath('overseas-candidates'),
  ];
  for (const path of required) assert.ok(existsSync(join(root, path)), path);
  const stages = rebuildStages();
  assert.equal(stages.filter(stage => stage.script === 'migrate-catalog.ts').length, MIGRATION_SNAPSHOTS.length);
  assert.equal(stages.filter(stage => stage.script === 'apply-names.ts').length, NAME_SNAPSHOTS.length);
  assert.equal(stages.filter(stage => stage.script === 'audit-names.ts').length, 1);
});

test('name coverage excludes domestic places and reports overseas gaps', () => {
  const summary = nameCoverage([
    ['cn:1', '北京', 'Beijing', '北京', 'CN', 116.4, 100],
    ['wd:Q1', '东京', 'Tokyo', '东京', 'JP', 139.7, 100],
    ['wd:Q2', 'Example', 'Example', 'Region', 'US', -1, 100],
  ]);
  assert.equal(summary.total, 2);
  assert.equal(summary.containsHan, 1);
  assert.equal(summary.withoutHan, 1);
  assert.deepEqual(summary.missingByCountry, { US: 1 });
});

test('isolated rebuild reproduces current resources', () => {
  const directory = fixture();
  try {
    const before = hashes(directory);
    rebuild(directory, { quiet: true });
    assert.deepEqual(hashes(directory), before);
  } finally { rmSync(directory, { recursive: true, force: true }); }
});

test('failed rebuild leaves every resource unchanged', () => {
  const directory = fixture();
  try {
    writeFileSync(join(directory, 'tools/birthplaces/sources/overseas-global-migration-2026-11-11.json'), '{broken');
    const before = hashes(directory);
    assert.throws(() => rebuild(directory, { quiet: true }), /failed|JSON|Unexpected/);
    assert.deepEqual(hashes(directory), before);
  } finally { rmSync(directory, { recursive: true, force: true }); }
});

test('catalog writes reject absolute and escaping paths without touching the destination', t => {
  const directory = mkdtempSync(join(tmpdir(), 'zhiji-catalog-boundary-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const catalog = join(directory, 'catalog');
  const outside = join(directory, 'outside.txt');
  mkdirSync(catalog);
  writeFileSync(outside, 'before');

  assert.throws(
    () => writeFilesAtomically(catalog, new Map([['../outside.txt', 'relative escape']])),
    /Catalog path escapes root/,
  );
  assert.throws(
    () => writeFilesAtomically(catalog, new Map([[outside, 'absolute escape']])),
    /Catalog path must be relative/,
  );
  assert.throws(
    () => writeFilesAtomically(catalog, new Map([['assets/../../outside.txt', 'nested escape']])),
    /Catalog path escapes root/,
  );
  assert.equal(readFileSync(outside, 'utf8'), 'before');
});

test('catalog writes reject symbolic links below the root and keep outside files intact', t => {
  const directory = mkdtempSync(join(tmpdir(), 'zhiji-catalog-symlink-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const catalog = join(directory, 'catalog');
  const outside = join(directory, 'outside');
  mkdirSync(catalog);
  mkdirSync(outside);
  writeFileSync(join(outside, 'marker.txt'), 'before');
  symlinkSync(outside, join(catalog, 'assets'), process.platform === 'win32' ? 'junction' : 'dir');

  assert.throws(
    () => writeFilesAtomically(catalog, new Map([['assets/marker.txt', 'after']])),
    /Catalog path contains a symbolic link/,
  );
  assert.equal(readFileSync(join(outside, 'marker.txt'), 'utf8'), 'before');
  assert.deepEqual(readdirSync(outside), ['marker.txt']);
});

test('catalog writes reject a symbolic link at the target file', {
  skip: process.platform === 'win32',
}, t => {
  const directory = mkdtempSync(join(tmpdir(), 'zhiji-catalog-target-link-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const catalog = join(directory, 'catalog');
  const target = join(catalog, 'assets/data/place.json');
  const outside = join(directory, 'outside.json');
  mkdirSync(dirname(target), { recursive: true });
  writeFileSync(outside, 'before');
  symlinkSync(outside, target, 'file');

  assert.throws(
    () => writeFilesAtomically(catalog, new Map([['assets/data/place.json', 'after']])),
    /Catalog path contains a symbolic link/,
  );
  assert.equal(readFileSync(outside, 'utf8'), 'before');
});

test('catalog writes allow a symbolic-link root and safely create nested directories', t => {
  const directory = mkdtempSync(join(tmpdir(), 'zhiji-catalog-root-link-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const catalog = join(directory, 'catalog');
  const linkedRoot = join(directory, 'linked-catalog');
  mkdirSync(catalog);
  symlinkSync(catalog, linkedRoot, process.platform === 'win32' ? 'junction' : 'dir');

  writeFilesAtomically(linkedRoot, new Map([
    ['assets/data/places.json', 'first'],
    ['assets/data/nested/places.json', 'second'],
  ]));
  assert.equal(readFileSync(join(catalog, 'assets/data/places.json'), 'utf8'), 'first');
  assert.equal(readFileSync(join(catalog, 'assets/data/nested/places.json'), 'utf8'), 'second');
});

for (const rollbackFails of [false, true]) {
  const name = rollbackFails
    ? 'failed catalog rollback reports a recoverable original and permits retry'
    : 'second catalog replacement failure restores the first and permits retry';
  test(name, t => {
    const directory = fixture();
    t.after(() => rmSync(directory, { recursive: true, force: true }));
    const before = hashes(directory);
    const world = join(directory, WORLD_PATH);
    const zones = join(directory, ZONES_PATH);
    const updatedWorld = readFileSync(world, 'utf8') + '\n';
    const changes = new Map([
      [WORLD_PATH, updatedWorld],
      [ZONES_PATH, readFileSync(zones, 'utf8') + '\n'],
    ]);
    const replacementError = new Error('second replacement failed');
    const rollbackError = new Error('first replacement could not be restored');
    const rename = fs.renameSync;
    const mock = t.mock.method(fs, 'renameSync', (source: PathLike, target: PathLike) => {
      if (target === zones) throw replacementError;
      if (rollbackFails && target === world && String(source).includes('.restore-')) throw rollbackError;
      rename(source, target);
    });
    syncBuiltinESMExports();

    let backup: string | undefined;
    try {
      assert.throws(() => writeCatalog(directory, changes), error => {
        if (!rollbackFails) return error === replacementError;
        assert.ok(error instanceof AggregateError);
        assert.equal(error.cause, replacementError);
        assert.deepEqual(error.errors, [replacementError, rollbackError]);
        assert.ok(error.message.includes(replacementError.message));
        assert.ok(error.message.includes(rollbackError.message));
        assert.ok(error.message.includes(`Rollback failed for ${JSON.stringify(world)}`));
        const recoveryPath = / from ("(?:[^"\\]|\\.)*") before retrying\./.exec(error.message);
        assert.ok(recoveryPath);
        const preserved = JSON.parse(recoveryPath[1]) as string;
        const recoveryDirectory = dirname(preserved);
        assert.equal(dirname(recoveryDirectory), tmpdir());
        assert.ok(basename(recoveryDirectory).startsWith('zhiji-places-recovery-'));
        t.after(() => rmSync(recoveryDirectory, { recursive: true, force: true }));
        backup = preserved;
        return true;
      });
    } finally {
      mock.mock.restore();
      syncBuiltinESMExports();
    }

    if (rollbackFails) {
      assert.ok(backup);
      assert.deepEqual(hashes(directory), { ...before, [WORLD_PATH]: sha256(updatedWorld) });
      assert.equal(sha256(readFileSync(backup)), before[WORLD_PATH]);
      cpSync(backup, world);
    }
    assert.deepEqual(hashes(directory), before);
    assert.equal(changes.has(MANIFEST_PATH), false);

    const manifest = writeCatalog(directory, changes);
    assert.deepEqual(readJson(directory, MANIFEST_PATH), manifest);
    const expected: Record<string, string> = { ...before, [MANIFEST_PATH]: sha256(json(manifest, true)) };
    for (const [path, content] of changes) {
      assert.equal(manifest.sha256[path], sha256(content));
      expected[path] = sha256(content);
    }
    assert.equal(manifest.sha256[MANIFEST_PATH], undefined);
    assert.deepEqual(hashes(directory), expected);
  });
}

test('repository resource validation uses its own place catalog and snapshots', t => {
  const checkout = realpathSync(mkdtempSync(join(tmpdir(), 'zhiji-resource-root-')));
  t.after(() => rmSync(checkout, { recursive: true, force: true }));
  const inputs = [
    'assets',
    'crates/zhiji_ui/src/tokens.rs',
    'tools/birthplaces',
    'tools/checks',
    'tools/cli.ts',
    'tools/verify.ts',
  ];
  for (const path of inputs) {
    const target = join(checkout, path);
    mkdirSync(dirname(target), { recursive: true });
    cpSync(join(root, path), target, { recursive: true });
  }
  mkdirSync(join(checkout, 'src'));

  const env = { ...process.env, ZHIJI_PLACES_ROOT: root };
  const verify = () => spawnSync(process.execPath, ['tools/verify.ts', 'resources'], {
    cwd: checkout, encoding: 'utf8', env,
  });

  const baseline = verify();
  assert.ifError(baseline.error);
  assert.equal(baseline.status, 0, baseline.stderr);
  assert.match(baseline.stdout, /distinct name assignments/);
  assert.match(baseline.stdout, /selectable overseas cities/);

  const snapshot = readJson<{ places: { id: string }[] }>(checkout, nameAuditSnapshots()[0]);
  const catalog = readJson<WorldCatalog>(checkout, WORLD_PATH);
  const assigned = catalog.places.find(place => place[0] === snapshot.places[0].id);
  assert.ok(assigned);
  const originalCatalog = readFileSync(join(checkout, WORLD_PATH), 'utf8');
  assigned[1] += '测试';
  writeCatalog(checkout, new Map([[WORLD_PATH, json(catalog)]]));

  const changedName = verify();
  assert.ifError(changedName.error);
  assert.equal(changedName.status, 1, changedName.stdout);
  assert.match(changedName.stderr, /Changed or duplicate name assignment/);

  writeCatalog(checkout, new Map([[WORLD_PATH, originalCatalog], [MAJOR_CITIES_PATH, json({ ids: [] })]]));
  const staleCities = verify();
  assert.ifError(staleCities.error);
  assert.equal(staleCities.status, 1, staleCities.stdout);
  assert.match(staleCities.stderr, /Selectable overseas city list is stale/);

  const standalone = spawnSync(process.execPath, ['tools/birthplaces/generate-major-cities.ts', '--check'], {
    cwd: checkout, encoding: 'utf8', env,
  });
  assert.ifError(standalone.error);
  assert.equal(standalone.status, 0, standalone.stderr);
  assert.match(standalone.stdout, /selectable overseas cities/);
});
