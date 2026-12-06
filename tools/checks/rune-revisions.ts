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

/** 以工作区的 Rune 主依赖为准，检查成员依赖、平台依赖和 Cargo 补丁。 */
export function verifyRuneRevisions(manifests: ReadonlyMap<string, string>): void {
  const documents = new Map([...manifests].map(([file, source]) => [file, parse(source)]));
  const root = documents.get('Cargo.toml');
  const workspaceDependencies = table(table(root?.workspace)?.dependencies);
  const rune = table(workspaceDependencies?.rune);
  const expected = rune?.rev;
  if (!usesRune(rune?.git) || typeof expected !== 'string' || !REVISION.test(expected)) {
    throw Error('Cargo.toml [workspace.dependencies.rune] must pin the Rune Git repository to a full commit SHA');
  }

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
