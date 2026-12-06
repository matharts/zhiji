import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { mergeScope } from '../tools/checks/merge-scope.ts';

test('独立文档无需桌面或官网检查', () => {
  assert.deepEqual(mergeScope(['README.md', 'docs/testing.md', 'docs/research/notes.md']), { desktop: false, website: false });
});

test('README 配图沿用独立文档检查，混合改动仍检查源码', () => {
  const image = 'docs/images/readme/app-icon.png';
  assert.deepEqual(mergeScope([image]), { desktop: false, website: false });
  assert.deepEqual(mergeScope(['README.md', image]), { desktop: false, website: false });
  assert.deepEqual(mergeScope([image, 'src/app/state.rs']), { desktop: true, website: false });
  assert.deepEqual(mergeScope([image, 'website/src/pages/guide.astro']), { desktop: false, website: true });
});

test('官网和桌面变更各走对应的检查', () => {
  assert.deepEqual(mergeScope(['website/src/pages/guide.astro', '.github/workflows/website.yml']), { desktop: false, website: true });
  assert.deepEqual(mergeScope(['website/src/pages/index.astro', 'crates/zhiji_core/src/lib.rs']), { desktop: true, website: true });
  for (const path of [
    'src/app/state.rs', 'Cargo.lock', '.github/workflows/desktop.yml',
    'assets/fonts/ZhijiHanSupplement.ttf', 'packaging/linux/zhiji.desktop',
    'tests/visual_regression.rs', 'tests/font_tools.test.ts', 'tests/fixtures/visual/reference-1x.png',
    'tools/birthplaces/rebuild-catalog.ts', 'tools/calendar-validation/Cargo.toml', 'tools/fonts/README.md',
  ]) {
    assert.deepEqual(mergeScope([path]), { desktop: true, website: false }, path);
  }
});

test('两端共用的数据、合并检查本身和未识别路径都走两套检查', () => {
  for (const path of [
    'docs/user-guide.md', 'tests/fixtures/simulator-oracle.json', 'tests/merge_scope.test.ts',
    'tools/verify.ts', 'mise.toml', '.github/workflows/merge-checks.yml',
    'docs/images/other.png', 'docs/images/readme/tool.ts', 'new-file',
  ]) {
    assert.deepEqual(mergeScope([path]), { desktop: true, website: true }, path);
  }
});

test('比较整批提交，覆盖跨目录改名与浅克隆基线回退', t => {
  const cwd = mkdtempSync(join(tmpdir(), 'zhiji-ci-scope-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const options = { cwd, encoding: 'utf8' as const };
  const git = (...args: string[]) => execFileSync('git', args, options).trim();
  const commit = (message: string) => {
    git('add', '--all');
    git('-c', 'user.name=CI scope', '-c', 'user.email=ci@example.com', '-c', 'commit.gpgsign=false', 'commit', '-qm', message);
    return git('rev-parse', 'HEAD');
  };
  const script = fileURLToPath(new URL('../tools/checks/merge-scope.ts', import.meta.url));
  const scope = (base: string, head: string) => execFileSync(process.execPath, [script, base, head], options);

  git('init', '-q');
  mkdirSync(join(cwd, 'website'));
  writeFileSync(join(cwd, 'website', 'sample file.txt'), 'website');
  const beforePush = commit('Initial website');

  mkdirSync(join(cwd, 'src'));
  git('mv', 'website/sample file.txt', 'src/sample file.txt');
  const moved = commit('Move a website file into desktop');
  writeFileSync(join(cwd, 'README.md'), 'Standalone documentation');
  const documented = commit('Update documentation');
  writeFileSync(join(cwd, 'src', 'sample file.txt'), 'desktop');
  const desktop = commit('Update desktop');

  assert.equal(scope(beforePush, 'HEAD'), 'desktop=true\nwebsite=true\n');
  assert.equal(scope(moved, documented), 'desktop=false\nwebsite=false\n');
  assert.equal(scope(moved, 'HEAD'), 'desktop=true\nwebsite=false\n');
  assert.equal(scope('HEAD^1', 'HEAD'), 'desktop=true\nwebsite=false\n');

  mkdirSync(join(cwd, 'website'), { recursive: true });
  writeFileSync(join(cwd, 'website', 'sample file.txt'), 'new website');
  commit('Update website');

  const shallow = join(cwd, 'shallow');
  git('clone', '--quiet', '--depth=1', pathToFileURL(cwd).href, shallow);
  const shallowOptions = { ...options, cwd: shallow };
  assert.equal(execFileSync('git', ['rev-parse', '--is-shallow-repository'], shallowOptions).trim(), 'true');
  const pushScope = (base: string, head = 'HEAD') => execFileSync(process.execPath, [script, base, head, '--push'], shallowOptions);
  assert.equal(pushScope(desktop), 'desktop=false\nwebsite=true\n');
  assert.equal(pushScope(moved, desktop), 'desktop=true\nwebsite=false\n');
  assert.equal(pushScope(beforePush), 'desktop=true\nwebsite=true\n');
  for (const missing of ['', '0'.repeat(40), 'f'.repeat(40)]) {
    assert.equal(pushScope(missing), 'desktop=true\nwebsite=true\n');
  }
});
