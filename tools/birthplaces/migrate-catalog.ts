#!/usr/bin/env node
// 应用已审阅的跨来源迁移，全部转换成功后再提交地点、时区和清单。
import {
  type Place,
  type WorldCatalog,
  type ZoneCatalog,
  WORLD_PATH,
  ZONES_PATH,
  json,
  placesRoot,
  readJson,
  writeCatalog,
} from './catalog.ts';
import { MIGRATION_SNAPSHOTS, snapshotPath } from './pipeline.ts';
import { runCli } from '../cli.ts';

interface MigrationPlace {
  oldId: string;
  id: string;
  oldEnglish: string;
  english: string;
  oldCountry: string;
  country: string;
  oldLongitude: number;
  longitude: number;
  name: string;
  region: string;
  population: number;
  timezones: string[];
}

export interface MigrationSnapshot {
  regionNames: Record<string, string>;
  places: MigrationPlace[];
}

export interface MigrationResult {
  migrated: number;
  localized: number;
}

/**
 * 完整校验后才更新传入的地点与时区目录；验证失败时两者保持原样。
 * 每批旧 ID 和目标 ID 各自唯一且互不重叠，已迁移地点允许按新身份重放。
 */
export function applyMigration(
  world: WorldCatalog,
  zones: ZoneCatalog,
  migration: MigrationSnapshot,
): MigrationResult {
  const existingIndex = new Map(world.places.map((place, index) => [place[0], index]));
  if (existingIndex.size !== world.places.length) throw Error('Duplicate existing place IDs');
  const places = [...world.places];
  const oldIds = new Set<string>();
  const targetZones = new Map<string, string[]>();
  for (const item of migration.places) {
    if (typeof item.oldId !== 'string' || !item.oldId || typeof item.id !== 'string' || !item.id) {
      throw Error('Migration source and target IDs must be nonempty strings');
    }
    if (oldIds.has(item.oldId)) throw Error(`Duplicate migration source: ${item.oldId}`);
    if (targetZones.has(item.id)) throw Error(`Duplicate migration target: ${item.id}`);
    if (item.oldId === item.id || oldIds.has(item.id) || targetZones.has(item.oldId)) {
      throw Error(`Overlapping migration IDs: ${item.oldId} → ${item.id}`);
    }
    const old = existingIndex.get(item.oldId);
    const current = existingIndex.get(item.id);
    if (old !== undefined && (current !== undefined || Object.hasOwn(zones, item.id))) {
      throw Error(`Migration target already exists: ${item.id}`);
    }
    const index = old ?? current;
    if (index === undefined) throw Error(`Missing migration: ${item.oldId} → ${item.id}`);
    const original = world.places[index];
    if (old !== undefined && (original[2] !== item.oldEnglish || original[4] !== item.oldCountry || original[5] !== item.oldLongitude)) {
      throw Error(`Existing record changed: ${item.oldId}`);
    }
    if (current !== undefined && (original[2] !== item.english || original[4] !== item.country || original[5] !== item.longitude)) {
      throw Error(`Migrated record changed: ${item.id}`);
    }
    if (!Number.isFinite(item.longitude) || item.longitude < -180 || item.longitude > 180 || !item.timezones.length || !Number.isSafeInteger(item.population) || item.population < 0) {
      throw Error(`Invalid migration: ${item.id}`);
    }
    places[index] = [item.id, item.name, item.english, item.region, item.country, item.longitude, item.population];
    oldIds.add(item.oldId);
    targetZones.set(item.id, [...new Set(item.timezones)].sort());
  }
  for (const [index, place] of places.entries()) {
    const region = migration.regionNames[`${place[4]}|${place[3]}`];
    if (region && region !== place[3]) {
      const localizedPlace: Place = [...place];
      localizedPlace[3] = region;
      places[index] = localizedPlace;
    }
  }
  const localized = Object.keys(migration.regionNames).length;

  world.places = places;
  for (const id of oldIds) delete zones[id];
  for (const [id, timezones] of targetZones) zones[id] = timezones;
  world.source = 'GeoNames cities15000; selected places from Wikidata, OpenStreetMap and Natural Earth';
  world.sourceUrl = 'https://www.wikidata.org/; https://www.openstreetmap.org/; https://download.geonames.org/export/dump/; https://www.naturalearthdata.com/';
  world.license = 'CC BY 4.0; CC0; ODbL 1.0';
  return { migrated: migration.places.length, localized };
}

/** CLI 只负责读取固定快照并委托共享提交层。 */
function main(): void {
  const root = placesRoot();
  const snapshot = process.argv[2] ?? snapshotPath(MIGRATION_SNAPSHOTS[0]);
  const migration = readJson<MigrationSnapshot>(root, snapshot);
  const world = readJson<WorldCatalog>(root, WORLD_PATH);
  const zones = readJson<ZoneCatalog>(root, ZONES_PATH);
  const result = applyMigration(world, zones, migration);
  writeCatalog(root, new Map([
    [WORLD_PATH, json(world)],
    [ZONES_PATH, json(zones)],
  ]));
  console.log(`Migrated ${result.migrated} places and localized ${result.localized} region names.`);
}

runCli(main, import.meta.main);
