import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { brokenDocumentationLinks } from '../tools/checks/docs-links.ts';

const root = fileURLToPath(new URL('../', import.meta.url));

test('活跃文档的仓库内文件与 Markdown 锚点存在', () => {
  const paths = execFileSync('git', ['ls-files', '--cached', '--others', '--exclude-standard', '-z'], {
    cwd: root, encoding: 'utf8',
  }).split('\0').filter(Boolean);
  assert.ok(paths.includes('README.md') && paths.includes('docs/testing.md'));
  assert.deepEqual(brokenDocumentationLinks(root, paths), []);
});

test('检查实际 Markdown 和 HTML 链接，跳过代码、外链与历史正文', t => {
  const dir = mkdtempSync(join(tmpdir(), 'zhiji-docs-links-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const files = {
    'README.md': [
      '[设置说明][guide]',
      '[同名章节](docs/使用%20说明.md#检查-入口-1)',
      '[中文](/docs/使用%20说明.md#%E6%89%8B%E5%B7%A5)',
      '[目录](docs/)',
      '[仓库根目录](/)',
      '[归档](.scratch/audit.md#历史)',
      '[行号](src/main.rs#L1)',
      '![插图](docs/图%20片.png)',
      '[外部](https://example.test/missing#fragment) [邮箱](mailto:docs@example.test)',
      '[协议相对外链](//example.test/file)',
      '[缺失锚点](docs/使用%20说明.md#过时) [大小写错误](readme.md)',
      '[坏编码](docs/%GG.md) [离开仓库](../outside.md)',
      '',
      '<picture><source srcset="data:image/png,encoded 1x, docs/2x.png 2x"><img src="docs/图%20片.png"></picture>',
      '<a href="docs/deleted.md#旧章节">链接</a>',
      '',
      '```md',
      '[代码块](missing.md)',
      '```',
      '`[行内代码](missing.md)`',
      '<!-- <a href="comment.md">注释</a> -->',
      '',
      '[guide]: <docs/使用 说明.md?preview#检查-入口> "设置"',
    ].join('\n'),
    'docs/使用 说明.md': '## 检查 **入口**\n\n## 检查 入口\n\n<a name="手工"></a>',
    'docs/图 片.png': '',
    'src/main.rs': '',
    '.scratch/audit.md': '## 历史\n\n[已搬走](missing.md)',
  };
  for (const [path, content] of Object.entries(files)) {
    const target = join(dir, path);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, content);
  }
  const paths = [...Object.keys(files), 'docs/deleted.md'];
  assert.deepEqual(brokenDocumentationLinks(dir, paths), [
    'README.md → docs/使用%20说明.md#过时（找不到 Markdown 锚点）',
    'README.md → readme.md（找不到仓库内目标）',
    'README.md → docs/%GG.md（链接编码无效）',
    'README.md → ../outside.md（找不到仓库内目标）',
    'README.md → docs/2x.png（找不到仓库内目标）',
    'README.md → docs/deleted.md#旧章节（找不到仓库内目标）',
  ]);
});
