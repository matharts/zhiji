import assert from 'node:assert/strict';
import test from 'node:test';
import { mergeScope } from '../tools/checks/merge-scope.ts';

test('独立文档无需桌面或官网检查', () => {
  assert.deepEqual(mergeScope(['README.md', 'docs/testing.md', 'docs/research/notes.md']), { desktop: false, website: false });
});

test('官网和桌面变更各走对应的检查', () => {
  assert.deepEqual(mergeScope(['website/src/pages/guide.astro', '.github/workflows/website.yml']), { desktop: false, website: true });
  assert.deepEqual(mergeScope(['src/app/state.rs', 'Cargo.lock', '.github/workflows/desktop.yml']), { desktop: true, website: false });
  assert.deepEqual(mergeScope(['website/src/pages/index.astro', 'crates/zhiji_core/src/lib.rs']), { desktop: true, website: true });
});

test('两端共用的数据、合并检查本身和未识别路径都走两套检查', () => {
  for (const path of ['docs/user-guide.md', 'tests/fixtures/simulator-oracle.json', 'tools/verify.ts', '.github/workflows/merge-checks.yml', 'new-file']) {
    assert.deepEqual(mergeScope([path]), { desktop: true, website: true }, path);
  }
});
