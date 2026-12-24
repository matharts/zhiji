// 校验面向用户的更新说明并拼装完整的 GitHub Release 正文；不自动发布。
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { runCli } from '../cli.ts';
import { maxNotesBytes } from './updates.ts';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const repoUrl = 'https://github.com/matharts/zhiji';

export const ALLOWED_SECTIONS = ['新增', '改进', '修复', '兼容与说明'] as const;

const reservedInstallHeadings = new Set(['install', '安装', '安裝', 'インストール']);
const sectionOrder = new Map<string, number>(ALLOWED_SECTIONS.map((name, index) => [name, index]));
const versionPattern = /^\d+\.\d+\.\d+$/;
const tagPattern = /^[A-Za-z0-9._-]+$/;

/** 读取 Cargo.toml 中的应用版本作为默认发布版本。 */
function cargoVersion(): string {
  const version = /^version\s*=\s*"([^"]+)"/m.exec(readFileSync(join(root, 'Cargo.toml'), 'utf8'))?.[1];
  if (!version || !versionPattern.test(version)) throw Error('Cargo 版本不是正式三段版本');
  return version;
}

/** 比较两个三段正式版本号，返回负数、零或正数。 */
function compareVersions(left: string, right: string): number {
  const a = left.split('.').map(Number);
  const b = right.split('.').map(Number);
  for (let i = 0; i < 3; i += 1) {
    if (a[i] !== b[i]) return a[i] - b[i];
  }
  return 0;
}

/** 自动查找小于目标正式版本的最近 vX.Y.Z 标签；无可用标签时返回 undefined。 */
function detectPreviousTag(version: string): string | undefined {
  const result = spawnSync('git', ['tag', '--list', 'v*'], { cwd: root, encoding: 'utf8' });
  if (result.error || result.status !== 0) return undefined;
  return result.stdout
    .split(/\r?\n/)
    .map(line => line.trim())
    .filter(tag => tag.startsWith('v') && versionPattern.test(tag.slice(1)) && compareVersions(tag.slice(1), version) < 0)
    .sort((a, b) => compareVersions(b.slice(1), a.slice(1)))[0];
}

/** 按发布日志规范校验单份更新说明正文，返回全部问题列表。 */
export function validateReleaseNotes(version: string, rawText: string): string[] {
  const issues: string[] = [];
  if (!versionPattern.test(version)) {
    issues.push(`版本号必须为三段正式版本（X.Y.Z），当前为：${version}`);
  }
  const text = rawText.replace(/\r\n/g, '\n').trim();
  if (!text) {
    issues.push('更新说明不能为空');
    return issues;
  }
  const bytes = Buffer.byteLength(text, 'utf8');
  if (bytes > maxNotesBytes) {
    issues.push(`更新说明超过应用内清单上限：${bytes} / ${maxNotesBytes} 字节`);
  }

  let currentSection: { title: string; line: number; items: number } | undefined;
  let lastOrder = -1;
  let hasItem = false;
  const seenSections = new Set<string>();
  const lines = text.split('\n');

  for (let index = 0; index < lines.length; index += 1) {
    const lineNumber = index + 1;
    const raw = lines[index];
    const trimmed = raw.trim();
    if (!trimmed) continue;

    const heading = /^(#+)\s+(.*)$/.exec(trimmed);
    if (heading) {
      if (currentSection && currentSection.items === 0) {
        issues.push(`第 ${currentSection.line} 行：分组「${currentSection.title}」缺少条目`);
      }
      const level = heading[1].length;
      const title = heading[2].replace(/\s+#+$/, '').trim();
      if (level !== 2) {
        issues.push(`第 ${lineNumber} 行：分组标题必须使用二级标题（## ），当前为 ${heading[1]}`);
      }
      if (reservedInstallHeadings.has(title.toLowerCase())) {
        issues.push(`第 ${lineNumber} 行：「${title}」属于 GitHub Release 固定附段，不应写入 notes/${version}.txt`);
      } else if (!sectionOrder.has(title)) {
        issues.push(`第 ${lineNumber} 行：未知分组「${title}」，允许的分组为：${ALLOWED_SECTIONS.join('、')}`);
      } else {
        if (seenSections.has(title)) {
          issues.push(`第 ${lineNumber} 行：分组「${title}」重复出现`);
        }
        const order = sectionOrder.get(title) ?? 0;
        if (order < lastOrder) {
          issues.push(`第 ${lineNumber} 行：分组「${title}」顺序不正确，应按「${ALLOWED_SECTIONS.join(' → ')}」排列`);
        }
        seenSections.add(title);
        lastOrder = Math.max(lastOrder, order);
      }
      currentSection = { title, line: lineNumber, items: 0 };
      hasItem = false;
      continue;
    }

    if (!currentSection) {
      issues.push(`第 ${lineNumber} 行：正文条目必须放在分组标题（## ）下`);
      continue;
    }

    if (raw.startsWith('  ')) {
      if (!hasItem) {
        issues.push(`第 ${lineNumber} 行：补充说明行前必须有「- 」条目`);
      }
      continue;
    }

    if (raw.startsWith(' ') || raw.startsWith('\t')) {
      issues.push(`第 ${lineNumber} 行：补充说明行必须使用两个空格缩进`);
      continue;
    }

    if (raw.startsWith('- ')) {
      if (!raw.slice(2).trim()) {
        issues.push(`第 ${lineNumber} 行：条目内容不能为空`);
        continue;
      }
      currentSection.items += 1;
      hasItem = true;
      continue;
    }

    issues.push(`第 ${lineNumber} 行：条目必须以「- 」开头，补充说明请缩进两个空格`);
  }

  if (currentSection && currentSection.items === 0) {
    issues.push(`第 ${currentSection.line} 行：分组「${currentSection.title}」缺少条目`);
  }
  if (seenSections.size === 0 && !issues.some(item => item.includes('分组'))) {
    issues.push('更新说明至少需要一个分组标题（## ）');
  }
  return issues;
}

export interface RenderOptions {
  version: string;
  notes: string;
  previousTag?: string;
  unsignedMacos?: boolean;
}

/** 校验正文后拼装完整的 GitHub Release Markdown。 */
export function renderReleaseBody(options: RenderOptions): string {
  const { version, previousTag, unsignedMacos = false } = options;
  const notes = options.notes.replace(/\r\n/g, '\n').trim();
  const issues = validateReleaseNotes(version, notes);
  if (issues.length > 0) {
    throw Error(`更新说明不符合发布规范：\n- ${issues.join('\n- ')}`);
  }
  if (previousTag !== undefined && (!tagPattern.test(previousTag) || previousTag === `v${version}`)) {
    throw Error(`无效的对比标签：${previousTag}`);
  }

  const installLines = [
    '- **macOS**：Apple 芯片选择 `macos-aarch64`，Intel 芯片选择 `macos-x86_64`（解压 `zhiji-macos.zip` 后将 `知几.app` 拖入「应用程序」）。',
    '- **Windows**：选择 `x64-setup.exe` 安装包。',
    '- **Linux**：推荐 `AppImage`（支持应用内更新）；需要系统包管理器安装时选择 `.deb`。',
    '- 所有安装包均附带 `SHA-256` 校验值与签名更新清单，下载后可核对来源与完整性。',
  ];
  if (unsignedMacos) {
    installLines.push(
      '- **macOS 临时签名提示**：本版使用临时签名，未经 Apple 公证。首次安装或更新后启动时，macOS 可能提示无法验证开发者。请通过知几的官方发布页核对下载来源和 SHA-256；如确认继续，可在「系统设置 → 隐私与安全性」中选择「仍要打开」。',
    );
  }

  const linkLines = previousTag
    ? [
      `- 完整变更：[${previousTag}...v${version}](${repoUrl}/compare/${previousTag}...v${version})`,
      `- 问题反馈：[GitHub Issues](${repoUrl}/issues)`,
    ]
    : [`- 问题反馈：[GitHub Issues](${repoUrl}/issues)`];

  return `${notes}\n\n## 安装\n${installLines.join('\n')}\n\n## 相关链接\n${linkLines.join('\n')}\n`;
}

function readNotesFile(version: string): { path: string; text: string } {
  if (!versionPattern.test(version)) throw Error(`版本号必须为三段正式版本（X.Y.Z），当前为：${version}`);
  const path = join(root, 'packaging/updates/notes', `${version}.txt`);
  if (!existsSync(path)) throw Error(`找不到更新说明文件：packaging/updates/notes/${version}.txt`);
  return { path, text: readFileSync(path, 'utf8') };
}

function parseRenderArgs(args: string[]): { version: string; previousTag?: string; unsignedMacos: boolean; out?: string } {
  let version: string | undefined;
  let previousTag: string | undefined;
  let unsignedMacos = false;
  let out: string | undefined;

  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i];
    if (arg === '--unsigned-macos') {
      unsignedMacos = true;
    } else if (arg === '--prev') {
      const value = args[++i];
      if (!value) throw Error('--prev 缺少标签参数');
      previousTag = value;
    } else if (arg === '--out') {
      const value = args[++i];
      if (!value) throw Error('--out 缺少输出路径');
      out = value;
    } else if (arg.startsWith('-')) {
      throw Error(`未知参数：${arg}`);
    } else if (!version) {
      version = arg;
    } else {
      throw Error(`多余的位置参数：${arg}`);
    }
  }

  return { version: version ?? cargoVersion(), previousTag, unsignedMacos, out };
}

const USAGE = '用法：node tools/release/notes.ts check [版本号] | render [版本号] [--prev <上一标签>] [--unsigned-macos] [--out <路径>]';

runCli(() => {
  const command = process.argv[2];
  if (command === 'check') {
    if (process.argv.length > 4) throw Error(USAGE);
    const version = process.argv[3] ?? cargoVersion();
    const { text } = readNotesFile(version);
    const issues = validateReleaseNotes(version, text);
    if (issues.length > 0) {
      throw Error(`packaging/updates/notes/${version}.txt 不符合发布规范：\n- ${issues.join('\n- ')}`);
    }
    const bytes = Buffer.byteLength(text.replace(/\r\n/g, '\n').trim(), 'utf8');
    console.log(`已校验 packaging/updates/notes/${version}.txt（${bytes} / ${maxNotesBytes} 字节）`);
    return;
  }
  if (command === 'render') {
    const options = parseRenderArgs(process.argv.slice(3));
    const { text } = readNotesFile(options.version);
    const previousTag = options.previousTag ?? detectPreviousTag(options.version);
    const body = renderReleaseBody({
      version: options.version,
      notes: text,
      previousTag,
      unsignedMacos: options.unsignedMacos,
    });
    if (options.out) {
      const destination = resolve(process.cwd(), options.out);
      mkdirSync(dirname(destination), { recursive: true });
      writeFileSync(destination, body, 'utf8');
      console.log(`已生成 GitHub Release 正文：${options.out}`);
    } else {
      process.stdout.write(body);
    }
    return;
  }
  throw Error(USAGE);
}, import.meta.main);
