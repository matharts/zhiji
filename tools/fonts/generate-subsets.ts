#!/usr/bin/env node
// 使用 HarfBuzz 和 Node.js 生成项目的 OpenType 衍生字体。
import { createHash } from 'node:crypto';
import { closeSync, existsSync, mkdtempSync, mkdirSync, openSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
import { renameFont, replaceCff2 } from './sfnt.ts';
import { runCli } from '../cli.ts';

const usage = `Usage:
  node tools/fonts/generate-subsets.ts tc SOURCE_TC_VF.otf --output DIRECTORY
  node tools/fonts/generate-subsets.ts supplemental HANAMIN_B.ttf --output DIRECTORY
Requires hb-subset, and Adobe tx for tc. Existing output files are never overwritten.`;
const sourceHashes = {
  tc: '8b71377f002adbe22387a780b0a09b5e263e9404196df5411c0ff5d682dd2703',
  han: '829543436cdf7b4c6730e2af5806fa406f8ddf0d4b656e0cd49c58d4db1c8d3c',
};
/** 简繁体共用的字符范围；保留布局特性和全部区域变体。 */
const chinese = '20-7e,a0-ff,2000-206f,2e80-2eff,2f00-2fdf,3000-303f,3400-4dbf,4e00-9fff,f900-faff,ff00-ffef';
/** 读取并验证来源字体摘要，防止在未知源文件上生成衍生资源。 */
function checked(path: string, digest: string): void {
  const actual = createHash('sha256').update(readFileSync(path)).digest('hex');
  if (actual !== digest) throw Error(`Unexpected font source ${path}: SHA-256 ${actual}`);
}
/** 执行字体工具并保留失败输出，不吞掉外部命令错误。 */
function run(command: string, args: string[]): void {
  const r = spawnSync(command, args, { encoding: 'utf8', maxBuffer: 8 * 1024 * 1024 });
  if (r.error) throw Error(`Cannot run ${command}: ${r.error.message}`);
  if (r.status !== 0) throw Error(`${command} failed (${r.status}): ${r.stderr || r.stdout}`);
}
/** 在隔离目录生成单个子集，结束后清理 HarfBuzz 的参数和输出。 */
function subsetFont(source: string, unicode: string, extra: string[] = []): Buffer {
  const temp = mkdtempSync(join(tmpdir(), 'zhiji-fonts-'));
  try {
    const file = join(temp, 'subset.otf');
    const list = join(temp, 'unicode.txt');
    writeFileSync(list, unicode, { flag: 'wx' });
    run(process.env.HB_SUBSET || 'hb-subset', [
      source,
      `--output-file=${file}`,
      `--unicodes-file=${list}`,
      '--name-IDs=*',
      '--name-languages=*',
      '--name-legacy',
      ...extra,
    ]);
    return readFileSync(file);
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
}

function compactOutlines(font: Buffer): Buffer {
  const directory = mkdtempSync(join(tmpdir(), 'zhiji-outlines-'));
  try {
    const input = join(directory, 'subset.otf');
    const output = join(directory, 'outlines.cff2');
    writeFileSync(input, font);
    run(process.env.AFDKO_TX || 'tx', ['-cff2', '+S', '+b', '-o', output, input]);
    return replaceCff2(font, readFileSync(output));
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

/** 校验来源并生成单个目标字体，独占创建输出，写入失败时移除本次产物。 */
export function generateFont(
  mode: 'tc' | 'supplemental',
  source: string,
  outputDirectory: string,
  expectedSourceHash: string,
  subset = subsetFont,
): string {
  const target = mode === 'tc' ? 'ZhijiChineseSerif-VF.otf' : 'ZhijiHanSupplement.ttf';
  const out = resolve(outputDirectory);
  const destination = join(out, target);
  if (existsSync(destination)) throw Error('Output font already exists; choose an empty output directory');
  checked(source, expectedSourceHash);
  const font = mode === 'tc'
    ? compactOutlines(renameFont(
      subset(source, chinese, ['--layout-features=*']),
      'Zhiji Chinese Serif', 'ZhijiChineseSerif', null, true, 'ZhijiChineseSerif-ExtraLight',
    ))
    : renameFont(subset(source, '20bcf,20beb,25464,26b99'), 'Zhiji Han Supplement', 'ZhijiHanSupplement');

  mkdirSync(out, { recursive: true });
  const fd = openSync(destination, 'wx');
  try {
    try {
      writeFileSync(fd, font);
    } finally {
      closeSync(fd);
    }
  } catch (error) {
    rmSync(destination, { force: true });
    throw error;
  }
  return destination;
}

/** 解析命令参数并使用对应模式的固定来源摘要。 */
function main(): void {
  const args = process.argv.slice(2);
  const [mode, source, , out] = args;
  if (args.indexOf('--output') !== 2 || args.length !== 4 || !out || (mode !== 'tc' && mode !== 'supplemental')) {
    throw Error(usage);
  }
  console.log(generateFont(mode, source, out, mode === 'tc' ? sourceHashes.tc : sourceHashes.han));
}
runCli(main, import.meta.main);
