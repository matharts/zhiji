import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { isScalar, parseDocument } from 'yaml';
import { root } from './context.ts';

type Workflow = { jobs: Record<string, { steps?: unknown[] }> };

function pinned(reference: string): boolean {
  if (reference.startsWith('./')) return true;
  if (reference.startsWith('docker://')) return /@sha256:[0-9a-f]{64}$/u.test(reference);
  return /@[0-9a-f]{40}$/u.test(reference);
}

test('工作流中的外部操作与可复用工作流固定到不可变版本', () => {
  const directory = join(root, '.github/workflows');
  for (const file of readdirSync(directory).filter(name => /\.ya?ml$/u.test(name))) {
    const document = parseDocument(readFileSync(join(directory, file), 'utf8'));
    assert.deepEqual(document.errors, [], file);
    const workflow: Workflow = document.toJS();
    for (const [job, definition] of Object.entries(workflow.jobs)) {
      const jobPath = ['jobs', job];
      const paths = [jobPath, ...(definition.steps ?? []).map((_, index) => [...jobPath, 'steps', index])];
      for (const path of paths) {
        const uses = document.getIn([...path, 'uses'], true);
        if (uses === undefined) continue;
        assert.ok(isScalar(uses) && typeof uses.value === 'string', `${file} / ${path.join('/')}`);
        const reference = uses.value;
        assert.ok(pinned(reference), `${file} / ${job}: ${reference}`);
        if (!reference.startsWith('./') && !reference.startsWith('docker://')) {
          assert.match(uses.comment ?? '', /\bv?\d+(?:\.\d+)*\b/u, `${file}: ${reference} 缺少版本注释`);
        }
      }
    }
  }
});

test('标签、分支和短提交不能作为外部操作的版本', () => {
  for (const ref of ['owner/repo@v4', 'owner/repo/sub@main', 'owner/repo@abcdef0', 'docker://alpine:3']) {
    assert.equal(pinned(ref), false, ref);
  }
});
