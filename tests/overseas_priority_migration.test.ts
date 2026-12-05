import test, { type TestContext } from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
import {
  MANIFEST_PATH,
  WORLD_PATH,
  ZONES_PATH,
  sha256,
  type WorldCatalog,
  type ZoneCatalog,
} from '../tools/birthplaces/catalog.ts';
import { applyMigration, type MigrationSnapshot } from '../tools/birthplaces/migrate-catalog.ts';
import { MIGRATION_SNAPSHOTS, snapshotPath } from '../tools/birthplaces/pipeline.ts';

const script = resolve(import.meta.dirname, '../tools/birthplaces/migrate-catalog.ts');
const paths = [WORLD_PATH, ZONES_PATH, MANIFEST_PATH] as const;

function catalog(): { world: WorldCatalog; zones: ZoneCatalog } {
  return {
    world: {
      places: [['1', 'A', 'A', 'R', 'US', -1, 100], ['2', 'B', 'B', 'R', 'US', -2, 100]],
      source: 'Original source',
    },
    zones: { 1: ['America/New_York'], 2: ['America/Chicago'] },
  };
}

function row(oldId: string, id: string, english: string, longitude: number): MigrationSnapshot['places'][number] {
  return {
    oldId, id, oldEnglish: english, english, oldCountry: 'US', country: 'US',
    oldLongitude: longitude, longitude, name: english, region: 'R', population: 100,
    timezones: ['America/New_York'],
  };
}

function fixture(
  t: TestContext,
  world: WorldCatalog,
  zones: ZoneCatalog,
  snapshot: MigrationSnapshot,
  manifest = JSON.stringify({ version: 1, sha256: {} }),
) {
  const dir = mkdtempSync(join(tmpdir(), 'zhiji-migration-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const files = new Map([
    [WORLD_PATH, JSON.stringify(world)],
    [ZONES_PATH, JSON.stringify(zones)],
    [MANIFEST_PATH, manifest],
    [snapshotPath(MIGRATION_SNAPSHOTS[0]), JSON.stringify(snapshot)],
  ]);
  for (const [path, content] of files) {
    const target = join(dir, path);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, content);
  }
  return {
    contents: () => paths.map(path => readFileSync(join(dir, path), 'utf8')),
    run: () => spawnSync(process.execPath, [script], {
      env: { ...process.env, ZHIJI_PLACES_ROOT: dir }, encoding: 'utf8',
    }),
  };
}

// 同一非法批次在内存 API 与 CLI 两处都不能留下部分更新。
function assertRejected(
  t: TestContext,
  world: WorldCatalog,
  zones: ZoneCatalog,
  snapshot: MigrationSnapshot,
  message: RegExp,
): void {
  const original = structuredClone({ world, zones });
  assert.throws(() => applyMigration(world, zones, snapshot), message);
  assert.deepEqual({ world, zones }, original);

  const files = fixture(t, world, zones, snapshot);
  const before = files.contents();
  const result = files.run();
  assert.ifError(result.error);
  assert.equal(result.status, 1);
  assert.match(result.stderr, message);
  assert.deepEqual(files.contents(), before);
}

test('invalid population rejects migration without changing either catalog or manifest', t => {
  const { world, zones } = catalog();
  const places = [row('1', 'wd:Q1', 'A', -1), { ...row('2', 'wd:Q2', 'B', -2), population: 101.568 }];
  assertRejected(t, world, zones, { regionNames: {}, places }, /Invalid migration: wd:Q2/);
});

test('invalid manifest rejects migration without changing resources', t => {
  const { world, zones } = catalog();
  const migration = { regionNames: {}, places: [row('1', 'wd:Q1', 'A', -1)] };
  const files = fixture(t, world, zones, migration, '{broken');
  const before = files.contents();
  const result = files.run();
  assert.ifError(result.error);
  assert.equal(result.status, 1);
  assert.deepEqual(files.contents(), before);
});

test('rejects two destinations for the same source', t => {
  const { world, zones } = catalog();
  const places = [row('1', 'wd:Q1', 'A', -1), row('1', 'wd:Q2', 'A', -1)];
  assertRejected(t, world, zones, { regionNames: {}, places }, /Duplicate migration source: 1/);
});

test('rejects two sources for the same destination', t => {
  const { world, zones } = catalog();
  const places = [row('1', 'wd:Q1', 'A', -1), row('2', 'wd:Q1', 'B', -2)];
  assertRejected(t, world, zones, { regionNames: {}, places }, /Duplicate migration target: wd:Q1/);
});

test('rejects destinations that are already in either catalog', async t => {
  const places = [row('1', 'wd:Q1', 'A', -1), row('2', 'wd:Q2', 'B', -2)];
  await t.test('existing place', t => {
    const { world, zones } = catalog();
    world.places.push(['wd:Q2', 'Other place', 'Other place', 'R', 'US', -3, 100]);
    assertRejected(t, world, zones, { regionNames: {}, places }, /Migration target already exists: wd:Q2/);
  });
  await t.test('existing timezone entry', t => {
    const { world, zones } = catalog();
    zones['wd:Q2'] = ['America/Los_Angeles'];
    assertRejected(t, world, zones, { regionNames: {}, places }, /Migration target already exists: wd:Q2/);
  });
});

test('rejects overlapping sources and destinations regardless of input order', t => {
  const { world, zones } = catalog();
  world.places.push(['wd:Q3', 'C', 'C', 'R', 'US', -3, 100]);
  zones['wd:Q3'] = ['America/Chicago'];
  const places = [row('1', 'wd:Q1', 'A', -1), row('wd:Q1', 'wd:Q3', 'C', -3)];
  for (const order of [places, [...places].reverse()]) {
    assertRejected(t, world, zones, { regionNames: {}, places: order }, /Overlapping migration IDs/);
  }
});

test('commits a valid migration and replays it without changing resource bytes', t => {
  const { world, zones } = catalog();
  const snapshot = {
    regionNames: { 'US|R': '区域' },
    places: [{
      ...row('1', 'wd:Q1', 'A', -1),
      timezones: ['America/New_York', 'America/Chicago', 'America/New_York'],
    }],
  };
  const files = fixture(t, world, zones, snapshot);
  const first = files.run();
  assert.ifError(first.error);
  assert.equal(first.status, 0, first.stderr);
  const contents = files.contents();
  assert.deepEqual(JSON.parse(contents[0]).places, [
    ['wd:Q1', 'A', 'A', '区域', 'US', -1, 100],
    ['2', 'B', 'B', '区域', 'US', -2, 100],
  ]);
  assert.deepEqual(JSON.parse(contents[1]), {
    2: ['America/Chicago'],
    'wd:Q1': ['America/Chicago', 'America/New_York'],
  });
  assert.deepEqual(JSON.parse(contents[2]).sha256, {
    [WORLD_PATH]: sha256(contents[0]),
    [ZONES_PATH]: sha256(contents[1]),
  });
  const replay = files.run();
  assert.ifError(replay.error);
  assert.equal(replay.status, 0, replay.stderr);
  assert.deepEqual(files.contents(), contents);
});
