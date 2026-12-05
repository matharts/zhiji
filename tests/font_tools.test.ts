import { strict as assert } from 'node:assert';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import { generateFont } from '../tools/fonts/generate-subsets.ts';
import { coveredCodepoints, renameFont, tables } from '../tools/fonts/sfnt.ts';

const generator = fileURLToPath(new URL('../tools/fonts/generate-subsets.ts', import.meta.url));
const supplementalSource = fileURLToPath(new URL('../assets/fonts/ZhijiHanSupplement.ttf', import.meta.url));
const supplementalFixture = readFileSync(supplementalSource);
const supplementalHash = createHash('sha256').update(supplementalFixture).digest('hex');

// 字体改名仅影响名称及必要头部字段，字符覆盖与整体校验和仍须有效。
test('renaming preserves font tables, cmap and OpenType checksum', () => {
  const original = supplementalFixture;
  const result = renameFont(original, 'Zhiji Test Serif', 'ZhijiTestSerif', 'Regular');
  const before = tables(original), after = tables(result);
  for (const [tag, table] of before) {
    if (tag !== 'name' && tag !== 'head' && tag !== 'DSIG') assert.deepEqual(after.get(tag), table, tag);
  }
  assert.deepEqual([...coveredCodepoints(result)].sort((a,b)=>a-b), [...coveredCodepoints(original)].sort((a,b)=>a-b));
  let sum = 0;
  for (let i=0; i<result.length; i+=4) sum = (sum + result.readUInt32BE(i)) >>> 0;
  assert.equal(sum, 0xb1b0afba);
  assert.notDeepEqual(after.get('name'), before.get('name'));
});

// 可变字体改名后保留变体轴数据和原有 Unicode 覆盖。
test('variable font rename retains variation table and Unicode coverage', () => {
  const original = readFileSync(new URL('../assets/fonts/ZhijiChineseSerif-VF.otf', import.meta.url));
  const result = renameFont(original, 'Zhiji Test Serif', 'ZhijiTestSerif', null, true, 'ZhijiTestSerif-ExtraLight');
  assert.deepEqual(tables(result).get('fvar'), tables(original).get('fvar'));
  assert.deepEqual([...coveredCodepoints(result)].sort((a,b)=>a-b), [...coveredCodepoints(original)].sort((a,b)=>a-b));
});

// 中文字体必须同时保留简体、台湾繁体和香港繁体的语言系统及本地化字形特性。
test('chinese font keeps simplified and traditional locale features', () => {
  const font = readFileSync(new URL('../assets/fonts/ZhijiChineseSerif-VF.otf', import.meta.url));
  const text = font.toString('latin1');
  for (const tag of ['ZHS ', 'ZHT ', 'ZHH ', 'locl']) assert.ok(text.includes(tag), tag);
});

// 不完整字体必须显式拒绝，不能输出表面成功的衍生字体。
test('malformed input is rejected', () => {
  assert.throws(() => renameFont(Buffer.alloc(4), 'x', 'x'));
  assert.throws(() => coveredCodepoints(Buffer.alloc(4)));
});

// 生成器遇到既有目标文件应失败，并保留该文件原有字节。
test('generator refuses to replace an existing font', () => {
  const dir = mkdtempSync(join(tmpdir(), 'zhiji-font-test-'));
  try {
    const file = join(dir, 'ZhijiChineseSerif-VF.otf');
    writeFileSync(file, 'existing');
    const result = spawnSync(process.execPath, [generator, 'tc', 'unused.otf', '--output', dir], { encoding: 'utf8' });
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /already exists/);
    assert.equal(readFileSync(file, 'utf8'), 'existing');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// 使用随仓库提供的补充字体作为 HarfBuzz 替身的输入，验证目标路径和字体内容。
test('generator writes a readable supplemental font to the selected target', t => {
  const dir = mkdtempSync(join(tmpdir(), 'zhiji-font-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const output = generateFont('supplemental', supplementalSource, dir, supplementalHash, (source, unicode) => {
    assert.equal(source, supplementalSource);
    assert.equal(unicode, '20bcf,20beb,25464,26b99');
    return supplementalFixture;
  });
  assert.equal(output, join(dir, 'ZhijiHanSupplement.ttf'));
  assert.deepEqual(readdirSync(dir), ['ZhijiHanSupplement.ttf']);
  const generated = readFileSync(output);
  assert.deepEqual(coveredCodepoints(generated), coveredCodepoints(supplementalFixture));
  assert.ok(tables(generated).get('name')?.includes(Buffer.from('ZhijiHanSupplement', 'utf16le').swap16()));
});

// 生成子集失败后，输出目录中不留下半成品。
test('failed subsetting leaves the output directory empty', t => {
  const dir = mkdtempSync(join(tmpdir(), 'zhiji-font-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  assert.throws(
    () => generateFont('supplemental', supplementalSource, dir, supplementalHash, () => {
      throw Error('subset failed');
    }),
    /subset failed/,
  );
  assert.deepEqual(readdirSync(dir), []);
});

// 即使在子集生成期间有其他程序创建目标，也不能覆盖其内容。
test('generator preserves a supplemental target created during subsetting', t => {
  const dir = mkdtempSync(join(tmpdir(), 'zhiji-font-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const destination = join(dir, 'ZhijiHanSupplement.ttf');
  assert.throws(
    () => generateFont('supplemental', supplementalSource, dir, supplementalHash, () => {
      writeFileSync(destination, 'existing');
      return supplementalFixture;
    }),
    { code: 'EEXIST' },
  );
  assert.equal(readFileSync(destination, 'utf8'), 'existing');
});

// 命令行仍只接受具有固定摘要的原始字体。
test('supplemental CLI rejects source files outside the pinned digest', t => {
  const dir = mkdtempSync(join(tmpdir(), 'zhiji-font-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const result = spawnSync(process.execPath, [generator, 'supplemental', supplementalSource, '--output', dir], { encoding: 'utf8' });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /Unexpected font source/);
  assert.deepEqual(readdirSync(dir), []);
});
