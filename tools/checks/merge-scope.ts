import { execFileSync } from 'node:child_process';
import { runCli } from '../cli.ts';

const standaloneDocs = new Set([
  'README.md',
  'CONTRIBUTING.md',
  'docs/README.md',
  'docs/releasing.md',
  'docs/testing.md',
]);
const desktopFiles = new Set([
  'Cargo.toml',
  'Cargo.lock',
  'build.rs',
  'windows.rc',
  '.github/workflows/desktop.yml',
]);
const desktopDirectories = [
  'src/', 'crates/', 'packaging/', 'assets/', 'tests/',
  'tools/birthplaces/', 'tools/calendar-validation/', 'tools/fonts/',
];
const sharedFiles = new Set([
  'docs/user-guide.md',
  'tests/fixtures/simulator-oracle.json',
  'tests/merge_scope.test.ts',
]);

/** 共享输入和新路径默认验证桌面与官网。 */
export function mergeScope(paths: readonly string[]): { desktop: boolean; website: boolean } {
  let desktop = false;
  let website = false;
  for (const path of paths) {
    if (sharedFiles.has(path)) return { desktop: true, website: true };
    if (
      standaloneDocs.has(path)
      || path.startsWith('docs/research/')
      || (path.startsWith('docs/images/readme/') && /\.(?:png|webp)$/u.test(path))
    ) continue;
    if (path.startsWith('website/') || path === '.github/workflows/website.yml') {
      website = true;
    } else if (desktopFiles.has(path) || desktopDirectories.some(prefix => path.startsWith(prefix))) {
      desktop = true;
    } else {
      return { desktop: true, website: true };
    }
  }
  return { desktop, website };
}

/** 浅克隆从远端读取推送基线，基线未提供、为零或读取失败时请求保守回退。 */
function fetchPushBase(base: string): boolean {
  if (!/^[0-9a-f]+$/u.test(base) || /^0+$/u.test(base)) return false;
  try {
    execFileSync('git', ['fetch', '--quiet', '--no-tags', '--depth=1', 'origin', base], { stdio: 'ignore' });
    return true;
  } catch {
    return false;
  }
}

/** 比较完整提交范围，按删除和新增处理跨目录移动。 */
function main(): void {
  const [base, head, mode, ...extra] = process.argv.slice(2);
  const push = mode === '--push';
  if ((!base && !push) || !head || (mode !== undefined && !push) || extra.length) {
    throw Error('Usage: node tools/checks/merge-scope.ts <base> <head> [--push]');
  }
  if (push && !fetchPushBase(base)) {
    console.error('::warning::无法读取推送前的提交，将检查所有受支持的范围。');
    process.stdout.write('desktop=true\nwebsite=true\n');
    return;
  }
  const changed = execFileSync('git', ['diff', '--name-only', '--no-renames', '-z', '--end-of-options', base, head, '--'], {
    encoding: 'utf8', maxBuffer: 16 * 1024 * 1024,
  });
  const { desktop, website } = mergeScope(changed.split('\0').filter(Boolean));
  process.stdout.write(`desktop=${desktop}\nwebsite=${website}\n`);
}

runCli(main, import.meta.main);
