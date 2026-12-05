import { execFileSync } from 'node:child_process';
import { appendFileSync } from 'node:fs';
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

/** 共享输入和新路径默认验证桌面与官网。 */
export function mergeScope(paths: readonly string[]): { desktop: boolean; website: boolean } {
  let desktop = false;
  let website = false;
  for (const path of paths) {
    if (
      standaloneDocs.has(path)
      || path.startsWith('docs/research/')
      || (path.startsWith('docs/images/readme/') && /\.(?:png|webp)$/u.test(path))
    ) continue;
    if (path.startsWith('website/') || path === '.github/workflows/website.yml') {
      website = true;
    } else if (desktopFiles.has(path) || ['src/', 'crates/', 'packaging/'].some(prefix => path.startsWith(prefix))) {
      desktop = true;
    } else {
      return { desktop: true, website: true };
    }
  }
  return { desktop, website };
}

/** 对比 GitHub 生成的合并提交与其目标分支父提交，按删除和新增处理移动。 */
function main(): void {
  const outputPath = process.env.GITHUB_OUTPUT;
  if (!outputPath) throw Error('GITHUB_OUTPUT is required.');
  const changed = execFileSync('git', ['diff', '--name-only', '--no-renames', '-z', 'HEAD^1', 'HEAD', '--'], {
    encoding: 'utf8', maxBuffer: 16 * 1024 * 1024,
  });
  const { desktop, website } = mergeScope(changed.split('\0').filter(Boolean));
  appendFileSync(outputPath, `desktop=${desktop}\nwebsite=${website}\n`);
}

runCli(main, import.meta.main);
