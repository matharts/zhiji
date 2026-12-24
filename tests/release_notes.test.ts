import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { renderReleaseBody, validateReleaseNotes } from '../tools/release/notes.ts';

test('接受带导语和三级功能域子分组的发布说明', () => {
  const notes = [
    '这一版让更新前就能直接看清改动内容，并改进了印章配色与盘边批注体验。',
    '',
    '## 升级注意',
    '',
    '- 新版草稿格式说明及回退范围。',
    '',
    '## 新增',
    '',
    '- 在「设置 → 关于」检查更新时，可以直接阅读新版本改动。',
    '  无需再跳转到网页查看。',
    '',
    '## 改进',
    '',
    '### 批注与草稿',
    '',
    '- 笔画较多时，选中和拖动标注更流畅。',
    '',
    '### 出生时间与地点',
    '',
    '- 海外城市可以直接用中文名搜索，重名地点会显示经度方便区分。',
    '',
    '## 修复',
    '',
    '- 缩放并移动标注到盘边后，草稿现在可以正常保存。',
  ].join('\n');
  assert.deepEqual(validateReleaseNotes('0.3.0', notes), []);
});

test('接受补丁版的精简结构', () => {
  assert.deepEqual(validateReleaseNotes('0.2.1', '## 修复\n\n- 缩放命盘后可以正常保存草稿。'), []);
});

test('拒绝超限、分组错误、顺序错误及固定安装段', () => {
  assert.match(validateReleaseNotes('v0.3.0', '## 新增\n- 示例。').join('\n'), /三段正式版本/);
  assert.match(validateReleaseNotes('0.3.0', '   ').join('\n'), /不能为空/);
  assert.match(validateReleaseNotes('0.3.0', `## 新增\n- ${'改'.repeat(1400)}`).join('\n'), /4096 字节/);
  assert.match(validateReleaseNotes('0.3.0', '- 未分组条目。').join('\n'), /分组标题/);
  assert.match(validateReleaseNotes('0.3.0', '# 新增\n- 错误层级。').join('\n'), /二级分组/);
  assert.match(validateReleaseNotes('0.3.0', '### 子分组\n- 孤立子分组。').join('\n'), /必须放在分组标题/);
  assert.match(validateReleaseNotes('0.3.0', '## 命盘外观\n- 功能域分组。').join('\n'), /未知分组/);
  assert.match(validateReleaseNotes('0.3.0', '## 修复\n- 先修复。\n\n## 新增\n- 后新增。').join('\n'), /顺序不正确/);
  assert.match(validateReleaseNotes('0.3.0', '## 新增\n- 先新增。\n\n## 升级注意\n- 放错了位置。').join('\n'), /顺序不正确/);
  assert.match(validateReleaseNotes('0.3.0', '## 新增\n- 第一条。\n\n## 新增\n- 重复分组。').join('\n'), /重复出现/);
  assert.match(validateReleaseNotes('0.3.0', '## 新增\n\n## 修复\n- 有条目。').join('\n'), /缺少条目/);
  assert.match(validateReleaseNotes('0.3.0', '## 改进\n\n### 空子分组\n\n## 修复\n- 有条目。').join('\n'), /子分组「空子分组」缺少条目/);
  assert.match(validateReleaseNotes('0.3.0', '## 安装\n- 不应写在这里。').join('\n'), /固定附段/);
  assert.match(validateReleaseNotes('0.3.0', '## Install\n- 不应写在这里。').join('\n'), /固定附段/);
  assert.match(validateReleaseNotes('0.3.0', '## 新增\n* 使用星号。').join('\n'), /必须以「- 」开头/);
  assert.match(validateReleaseNotes('0.3.0', '## 新增\n- 条目。\n\t制表符缩进').join('\n'), /两个空格缩进/);
  assert.match(validateReleaseNotes('0.3.0', '## 新增\n  孤立补充行').join('\n'), /必须有「- 」条目/);
});

test('渲染极简 GitHub Release 正文，不堆砌表格与装饰块', () => {
  const notes = '这一版让批注和更新体验更顺手。\n\n## 修复\n\n- 缩放并移动标注到盘边后，草稿现在可以正常保存。';
  const signed = renderReleaseBody({
    version: '0.3.0',
    notes,
    previousTag: 'v0.2.0',
  });
  assert.ok(signed.startsWith(`${notes}\n\n## 安装\n\n`));
  assert.ok(signed.includes('https://zhiji.0x219.com/download/#installation'));
  assert.ok(signed.includes('[v0.2.0...v0.3.0](https://github.com/matharts/zhiji/compare/v0.2.0...v0.3.0)'));
  assert.ok(!signed.includes('未经 Apple 公证'));
  assert.ok(!signed.includes('<details>'));
  assert.ok(!signed.includes('---'));
  assert.ok(!signed.includes('> [!'));

  const unsigned = renderReleaseBody({
    version: '0.3.0',
    notes,
    unsignedMacos: true,
  });
  assert.ok(unsigned.includes('未经 Apple 公证'));
  assert.ok(!unsigned.includes('/compare/'));
  assert.throws(() => renderReleaseBody({ version: '0.3.0', notes, previousTag: 'v0.3.0' }), /无效的对比标签/);
});

test('命令行支持校验和输出文件，历史 0.2.0 说明会报出待迁移项', t => {
  const checkLegacy = spawnSync(process.execPath, ['tools/release/notes.ts', 'check', '0.2.0'], { encoding: 'utf8' });
  assert.equal(checkLegacy.status, 1);
  assert.match(checkLegacy.stderr, /未知分组「命盘外观」/);
  assert.match(checkLegacy.stderr, /未知分组「macOS 安装提示」/);

  const directory = mkdtempSync(join(tmpdir(), 'zhiji-release-notes-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  for (const file of ['tools/cli.ts', 'tools/release/updates.ts', 'tools/release/notes.ts'] as const) {
    const destination = join(directory, file);
    mkdirSync(dirname(destination), { recursive: true });
    copyFileSync(new URL(`../${file}`, import.meta.url), destination);
  }
  writeFileSync(join(directory, 'Cargo.toml'), '[package]\nname = "zhiji"\nversion = "0.3.0"\n');
  mkdirSync(join(directory, 'packaging/updates/notes'), { recursive: true });
  writeFileSync(
    join(directory, 'packaging/updates/notes/0.3.0.txt'),
    '这一版改进了更新体验。\n\n## 新增\n\n- 检查更新时可以直接在弹窗里阅读新版本改动。\n',
  );

  const script = join(directory, 'tools/release/notes.ts');
  const checked = spawnSync(process.execPath, [script, 'check'], { cwd: directory, encoding: 'utf8' });
  assert.equal(checked.status, 0, checked.stderr);
  assert.match(checked.stdout, /已校验 packaging\/updates\/notes\/0\.3\.0\.txt/);

  const output = join(directory, 'target/release-notes.md');
  const rendered = spawnSync(process.execPath, [script, 'render', '--prev', 'v0.2.0', '--unsigned-macos', '--out', output], {
    cwd: directory,
    encoding: 'utf8',
  });
  assert.equal(rendered.status, 0, rendered.stderr);
  const content = readFileSync(output, 'utf8');
  assert.ok(content.includes('## 新增\n\n- 检查更新时可以直接在弹窗里阅读新版本改动。'));
  assert.ok(content.includes('## 安装\n\n'));
  assert.ok(content.includes('未经 Apple 公证'));
  assert.ok(content.includes('[v0.2.0...v0.3.0](https://github.com/matharts/zhiji/compare/v0.2.0...v0.3.0)'));
});
