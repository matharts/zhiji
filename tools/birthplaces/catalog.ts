// 地点目录的共享类型、JSON 读取和资源提交，避免各生成脚本各自维护写入顺序。
import { createHash, randomUUID } from 'node:crypto';
import {
  closeSync,
  existsSync,
  fsyncSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, isAbsolute, join, relative, resolve, sep } from 'node:path';

/** 地点行的固定字段顺序；数组格式属于现有资源协议。 */
export type Place = [
  id: string,
  name: string,
  english: string,
  region: string,
  country: string,
  longitude: number,
  population: number,
];

export interface WorldCatalog {
  places: Place[];
  source?: string;
  sourceUrl?: string;
  license?: string;
  [key: string]: unknown;
}

export type ZoneCatalog = Record<string, string[]>;

export interface Manifest {
  version: number;
  sha256: Record<string, string>;
}

export const WORLD_PATH = 'assets/data/birthplace-regions.json';
export const ZONES_PATH = 'assets/data/birthplace-timezones.json';
export const COUNTRIES_PATH = 'assets/data/birthplace-countries.json';
export const MAJOR_CITIES_PATH = 'assets/data/birthplace-major-cities.json';
export const CHINA_PATH = 'assets/data/birthplace-china.json';
export const MANIFEST_PATH = 'assets/manifest.json';

/** 默认以当前工作目录为仓库根；测试和重建可通过参数或环境变量换根。 */
export function placesRoot(override?: string): string {
  return resolve(override ?? process.env.ZHIJI_PLACES_ROOT ?? process.cwd());
}

/**
 * 只允许访问根目录内的相对路径，防止生成脚本写到工作区之外。
 * 根目录本身可以是指向目录的符号链接；根目录以下的路径段及目标不能是符号链接。
 */
export function catalogPath(root: string, path: string): string {
  if (isAbsolute(path)) throw Error(`Catalog path must be relative: ${path}`);
  const absoluteRoot = resolve(root);
  if (!statSync(absoluteRoot).isDirectory()) throw Error(`Catalog root is not a directory: ${root}`);
  const target = resolve(absoluteRoot, path);
  const relativeTarget = relative(absoluteRoot, target);
  if (relativeTarget === '..' || relativeTarget.startsWith(`..${sep}`) || isAbsolute(relativeTarget)) {
    throw Error(`Catalog path escapes root: ${path}`);
  }

  const segments = relativeTarget === '' ? [] : relativeTarget.split(sep);
  let current = absoluteRoot;
  for (const [index, segment] of segments.entries()) {
    current = join(current, segment);
    const entry = lstatSync(current, { throwIfNoEntry: false });
    if (entry === undefined) break;
    if (entry.isSymbolicLink()) throw Error(`Catalog path contains a symbolic link: ${path}`);
    if (index < segments.length - 1 && !entry.isDirectory()) {
      throw Error(`Catalog path parent is not a directory: ${path}`);
    }
  }
  return target;
}

/** 读取并解析脚本固定的 JSON 输入；解析失败由调用方直接中止。 */
export function readJson<T>(root: string, path: string): T {
  const target = isAbsolute(path) ? path : catalogPath(root, path);
  return JSON.parse(readFileSync(target, 'utf8')) as T;
}

/** 资源文件保持单行，清单保持可审阅的缩进格式。 */
export function json(value: unknown, pretty = false): string {
  return `${JSON.stringify(value, null, pretty ? 2 : undefined)}\n`;
}

/** 返回资源清单使用的稳定 SHA-256 表示。 */
export function sha256(content: string | Buffer): string {
  return createHash('sha256').update(content).digest('hex');
}

interface StagedWrite {
  target: string;
  temporary: string;
  backup: string | null;
}

/** 预先暂存新旧内容，逐文件替换。失败时尝试回滚并保留未成功恢复的原件。 */
export function writeFilesAtomically(root: string, files: Map<string, string>): void {
  if (files.size === 0) return;
  // 备份放在资源树之外，以便重建与清单校验不会把它们当作资源。
  const recoveryDirectory = mkdtempSync(join(tmpdir(), 'zhiji-places-recovery-'));
  const staged: StagedWrite[] = [];
  const committed: StagedWrite[] = [];
  const temporaries = new Set<string>();
  const failures: unknown[] = [];
  const diagnostics: string[] = [];
  let keepRecovery = false;
  try {
    for (const [path, content] of files) {
      const target = catalogPath(root, path);
      mkdirSync(dirname(target), { recursive: true });
      const backup = existsSync(target) ? join(recoveryDirectory, String(staged.length)) : null;
      if (backup !== null) {
        writeDurable(backup, readFileSync(target));
      }
      const temporary = `${target}.tmp-${process.pid}-${randomUUID()}`;
      writeDurable(temporary, content, temporaries);
      staged.push({ target, temporary, backup });
    }
    for (const replacement of staged) {
      renameSync(replacement.temporary, replacement.target);
      temporaries.delete(replacement.temporary);
      committed.push(replacement);
    }
  } catch (error) {
    failures.push(error);
    for (const { target, backup } of committed.reverse()) {
      try {
        restore(target, backup, temporaries);
      } catch (rollbackError) {
        failures.push(rollbackError);
        if (backup !== null) keepRecovery = true;
        const destination = JSON.stringify(target);
        const action = backup === null
          ? `Remove the new file ${destination} before retrying.`
          : `Restore ${destination} from ${JSON.stringify(backup)} before retrying.`;
        diagnostics.push(`Rollback failed for ${destination}: ${String(rollbackError)}. ${action}`);
      }
    }
  }

  const updateFailed = failures.length > 0;
  const cleanup = (path: string, recursive = false) => {
    try {
      rmSync(path, { force: true, recursive });
    } catch (error) {
      failures.push(error);
      diagnostics.push(`Could not remove temporary path ${JSON.stringify(path)}: ${String(error)}.`);
    }
  };
  for (const temporary of temporaries) cleanup(temporary);
  if (!keepRecovery) cleanup(recoveryDirectory, true);

  if (diagnostics.length > 0) {
    const summary = updateFailed
      ? `Catalog update failed: ${String(failures[0])}`
      : 'Catalog update committed. Temporary cleanup failed.';
    throw new AggregateError(failures, [summary, ...diagnostics].join('\n'), { cause: failures[0] });
  }
  if (updateFailed) throw failures[0];
}

/** 校验清单后先准备新的资源与摘要，再最后替换清单。 */
export function writeCatalog(
  root: string,
  files: Map<string, string>,
): Manifest {
  const manifest = readJson<Manifest>(root, MANIFEST_PATH);
  if (manifest.version !== 1 || !manifest.sha256 || typeof manifest.sha256 !== 'object') {
    throw Error('Unsupported asset manifest');
  }
  const changes = new Map(files);
  changes.delete(MANIFEST_PATH);
  for (const [path, content] of changes) {
    if (path.startsWith('assets/')) manifest.sha256[path] = sha256(content);
  }
  changes.set(MANIFEST_PATH, json(manifest, true));
  writeFilesAtomically(root, changes);
  return manifest;
}

/** 写入并同步单个临时文件，替换操作仍在调用方最后执行。 */
function writeDurable(path: string, content: string | Buffer, temporaries?: Set<string>): void {
  const descriptor = openSync(path, 'wx', 0o666);
  temporaries?.add(path);
  try {
    writeFileSync(descriptor, content);
    fsyncSync(descriptor);
  } finally {
    closeSync(descriptor);
  }
}

/** 将保留的原件恢复到目标；新建的目标在回滚时删除。 */
function restore(path: string, backup: string | null, temporaries: Set<string>): void {
  if (backup === null) {
    rmSync(path, { force: true });
    return;
  }
  const temporary = `${path}.restore-${process.pid}-${randomUUID()}`;
  writeDurable(temporary, readFileSync(backup), temporaries);
  renameSync(temporary, path);
  temporaries.delete(temporary);
}
