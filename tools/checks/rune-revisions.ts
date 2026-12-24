import { parse } from 'smol-toml';

const DEPENDENCY_TABLES = ['dependencies', 'build-dependencies', 'dev-dependencies'];
const REVISION = /^[0-9a-f]{40}$/u;

/** 提取 TOML 表，避免把数组和普通值识别为依赖。 */
function table(value: unknown): Record<string, unknown> | undefined {
  return value && typeof value === 'object' && !Array.isArray(value)
    ? value as Record<string, unknown>
    : undefined;
}

/** HTTP、HTTPS 和 SSH 形式的 GitHub 地址可指向同一 Rune 仓库。 */
function usesRune(value: unknown): boolean {
  if (typeof value !== 'string') return false;
  const git = value.replace(/^git@github\.com:/iu, 'ssh://git@github.com/');
  if (!URL.canParse(git)) return false;
  const url = new URL(git);
  const path = url.pathname.replace(/\/+$/u, '').replace(/\.git$/iu, '').toLowerCase();
  return url.hostname.toLowerCase() === 'github.com' && path === '/anomalyco/rune';
}

/** 逐个列出内联表和独立表中的 Rune 来源，并保留诊断位置。 */
function* runeEntries(value: unknown, prefix: string): Generator<[string, unknown]> {
  const dependency = table(value);
  if (!dependency) return;
  if (usesRune(dependency.git)) {
    yield [prefix, dependency.rev];
    return;
  }
  for (const [name, entry] of Object.entries(dependency)) {
    yield* runeEntries(entry, `${prefix}.${name}`);
  }
}

/** 读取根清单中固定的 Rune 提交 SHA。 */
export function runeRevision(rootManifest: string): string {
  const root = parse(rootManifest);
  const workspaceDependencies = table(table(root.workspace)?.dependencies);
  const rune = table(workspaceDependencies?.rune);
  const expected = rune?.rev;
  if (!usesRune(rune?.git) || typeof expected !== 'string' || !REVISION.test(expected)) {
    throw Error('Cargo.toml [workspace.dependencies.rune] must pin the Rune Git repository to a full commit SHA');
  }
  return expected;
}

/** 返回 Cargo.toml 的 `[patch.crates-io]` 表中全部补丁包名。 */
function patchCratesIoNames(manifest: string): Set<string> {
  const document = parse(manifest);
  const cratesIo = table(table(document.patch)?.['crates-io']);
  return new Set(Object.keys(cratesIo ?? {}));
}

/** 提取根清单 `[patch.crates-io]` 中指向 Rune 仓库的补丁包名。 */
export function runePatchNames(rootManifest: string): string[] {
  const document = parse(rootManifest);
  const cratesIo = table(table(document.patch)?.['crates-io']) ?? {};
  return Object.entries(cratesIo)
    .filter(([, entry]) => usesRune(table(entry)?.git))
    .map(([name]) => name)
    .sort();
}

/** 解析 Cargo.lock 中各包名对应的 source 列表（本地包记为空字符串）。 */
function lockPackageSources(lockfile: string): Map<string, string[]> {
  const packages = new Map<string, string[]>();
  const document = parse(lockfile);
  const entries = Array.isArray(document.package) ? document.package : [];
  for (const entry of entries) {
    const pkg = table(entry);
    if (typeof pkg?.name !== 'string') continue;
    const sources = packages.get(pkg.name) ?? [];
    sources.push(typeof pkg.source === 'string' ? pkg.source : '');
    packages.set(pkg.name, sources);
  }
  return packages;
}

/** 判断 Cargo.lock 的 source 是否指向固定提交的 Rune 仓库。 */
function isPinnedRuneSource(source: string, rev: string): boolean {
  if (!source.startsWith('git+')) return false;
  const [urlPart, fragment] = source.slice(4).split('#');
  const baseUrl = urlPart.split('?')[0];
  return usesRune(baseUrl) && fragment === rev;
}

/** 以工作区的 Rune 主依赖为准，检查成员依赖、平台依赖和 Cargo 补丁。 */
export function verifyRuneRevisions(manifests: ReadonlyMap<string, string>): void {
  const rootSource = manifests.get('Cargo.toml');
  if (rootSource === undefined) {
    throw Error('Cargo.toml [workspace.dependencies.rune] must pin the Rune Git repository to a full commit SHA');
  }
  const expected = runeRevision(rootSource);
  const documents = new Map([...manifests].map(([file, source]) => [file, parse(source)]));

  const drift: string[] = [];
  for (const [file, document] of documents) {
    const scopes: [string, unknown][] = DEPENDENCY_TABLES.map(name => [name, document[name]]);
    scopes.push(
      ['workspace.dependencies', table(document.workspace)?.dependencies],
      ['target', document.target],
      ['patch', document.patch],
      ['replace', document.replace],
    );
    for (const [scope, value] of scopes) {
      for (const [entry, rev] of runeEntries(value, scope)) {
        if (rev !== expected) {
          drift.push(`${file} [${entry}]: expected rev ${expected}, found ${typeof rev === 'string' ? rev : '(missing rev)'}`);
        }
      }
    }
  }
  if (drift.length) throw Error(`Rune Git revisions disagree:\n${drift.join('\n')}`);
}

/** 核对本地 `[patch.crates-io]` 补丁、Cargo.lock 来源和随包许可证目录一一对应。 */
export function verifyRunePatches(
  rootManifest: string,
  lockfile: string,
  licenseDirectories: readonly string[],
): void {
  const expected = runeRevision(rootManifest);
  const patches = runePatchNames(rootManifest);
  const patchSet = new Set(patches);
  const licenseSet = new Set(licenseDirectories);
  const packages = lockPackageSources(lockfile);
  const problems: string[] = [];

  for (const name of patches) {
    const sources = packages.get(name) ?? [];
    if (!sources.length) {
      problems.push(`Cargo.toml [patch.crates-io.${name}] is not present in Cargo.lock`);
    } else {
      for (const source of sources) {
        if (!isPinnedRuneSource(source, expected)) {
          problems.push(`Cargo.lock ${name} uses unexpected source ${source || '(local)'}, expected Rune rev ${expected}`);
        }
      }
    }
    if (!licenseSet.has(name)) {
      problems.push(`packaging/licenses/rune-patches/${name} is missing for [patch.crates-io.${name}]`);
    }
  }

  for (const dir of [...licenseDirectories].sort()) {
    if (!patchSet.has(dir)) {
      problems.push(`packaging/licenses/rune-patches/${dir} has no matching [patch.crates-io] entry`);
    }
  }

  if (problems.length) throw Error(`Rune patch inventory is inconsistent:\n${problems.join('\n')}`);
}

/** 对比本地补丁表与固定提交的上游 Rune 清单，阻止漏同步或残留死补丁。 */
export function verifyRuneUpstreamPatches(
  rootManifest: string,
  upstreamManifest: string,
  lockfile: string,
): void {
  const localPatches = new Set(runePatchNames(rootManifest));
  const upstreamPatches = patchCratesIoNames(upstreamManifest);
  const packages = lockPackageSources(lockfile);
  const problems: string[] = [];

  for (const name of [...upstreamPatches].sort()) {
    if (!localPatches.has(name) && packages.has(name)) {
      problems.push(`upstream Rune patches ${name}, which appears in Cargo.lock without a matching [patch.crates-io.${name}] entry`);
    }
  }
  for (const name of [...localPatches].sort()) {
    if (!upstreamPatches.has(name)) {
      problems.push(`Cargo.toml [patch.crates-io.${name}] is no longer patched by upstream Rune`);
    }
  }

  if (problems.length) throw Error(`Rune patch table disagrees with upstream:\n${problems.join('\n')}`);
}
