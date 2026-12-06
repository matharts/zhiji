import { readFileSync, writeFileSync } from 'node:fs';
import GitHubSlugger from 'github-slugger';
import { marked, Parser, type Token, type Tokens } from 'marked';
import { runCli } from './cli.ts';

type GuideBody = { text: string[]; html: string };
type Section = { id: string; title: string; body: GuideBody; afterTable?: GuideBody };
type SourceSection = { id?: string; title: string; tokens: Token[] };
type ShortcutRow = [string, string, string];
type Shortcuts = { headings: ShortcutRow; rows: ShortcutRow[] };

/** 原生阅读沿用逐行排版，保留有序和无序列表的行首标记。 */
function nativeLines(tokens: Token[]): string[] {
  return tokens
    .map(token => token.raw)
    .join('')
    .split('\n')
    .filter(line => line.trim())
    .map(line => line.replaceAll('**', '').replaceAll('`', ''));
}

function renderBody(tokens: Token[]): GuideBody {
  return { text: nativeLines(tokens), html: Parser.parse(tokens) };
}

function shortcutRow(cells: Tokens.TableCell[], parser: Parser): ShortcutRow {
  const [action, mac, other, ...extra] = cells.map(({ tokens }) =>
    parser.parseInline(tokens, parser.textRenderer).trim());
  if (!action || !mac || !other || extra.length) throw Error('快捷键表每行需要操作和两个平台值');
  return [action, mac, other];
}

function readShortcuts(table: Tokens.Table, parser: Parser): Shortcuts {
  // GFM 渲染会忽略多余单元格，生成共享表前应从原始行识别这类录入错误。
  const threeColumns = /^\|(?:[^|\\]|\\.)*\|(?:[^|\\]|\\.)*\|(?:[^|\\]|\\.)*\|$/u;
  if (!table.raw.trimEnd().split('\n').every(line => threeColumns.test(line.trim()))) {
    throw Error('快捷键表需要三列，行首和行尾使用竖线');
  }

  const headings = shortcutRow(table.header, parser);
  if (headings[0] !== '操作' || headings[1] !== 'macOS' || headings[2] !== 'Windows / Linux') {
    throw Error('快捷键表的表头应为操作、macOS 和 Windows / Linux');
  }
  const rows = table.rows.map(cells => shortcutRow(cells, parser));
  if (!rows.length) throw Error('快捷键表缺少数据行');
  if (new Set(rows.map(([action]) => action)).size !== rows.length) throw Error('快捷键表包含重复操作');
  return { headings, rows };
}

/** 单次读取 Markdown，保留章节间引用，并生成两端各自使用的阅读内容。 */
export function serializeGuide(source: string): string {
  const parser = new Parser();
  const intro: Token[] = [];
  const drafts: SourceSection[] = [];
  let current: SourceSection | undefined;
  for (const token of marked.lexer(source)) {
    if (token.type === 'heading' && token.depth === 2) {
      const title = parser.parseInline((token as Tokens.Heading).tokens, parser.textRenderer).trim();
      current = { title, tokens: [] };
      drafts.push(current);
    } else if (token.type === 'html' && token.raw.trimStart().startsWith('<!-- guide-id:')) {
      const id = /^<!-- guide-id:\s*([a-z][a-z0-9-]*)\s*-->$/u.exec(token.raw.trim())?.[1];
      if (!id || !current || current.id || current.tokens.some(({ type }) => type !== 'space')) {
        throw Error('guide-id 注释放在二级标题后、正文前，每节只声明一次');
      }
      current.id = id;
    } else if (current || token.type !== 'heading' || token.depth !== 1) {
      (current?.tokens ?? intro).push(token);
    }
  }

  const slugger = new GitHubSlugger();
  // 页面保留独立的「调整盘面」及「导出」公开入口。
  const ids = new Set(['main', 'view', 'view-title', 'export']);
  const sections: Section[] = [];
  let shortcuts: Shortcuts | undefined;
  for (const { id: explicitId, title, tokens } of drafts) {
    const id = explicitId ?? slugger.slug(title);
    const headingId = id + '-title';
    if (!id || !title || ids.has(id) || ids.has(headingId)) {
      throw Error('使用帮助存在空标题或冲突的章节标识 ' + id);
    }
    ids.add(id);
    ids.add(headingId);
    if (id !== 'shortcuts') {
      sections.push({ id, title, body: renderBody(tokens) });
      continue;
    }
    const tables = tokens.filter(token => token.type === 'table') as Tokens.Table[];
    if (tables.length !== 1) throw Error('快捷键章节应包含一张分平台表');
    const [table] = tables;
    const index = tokens.indexOf(table);
    shortcuts = readShortcuts(table, parser);
    sections.push({
      id,
      title,
      body: renderBody(tokens.slice(0, index)),
      afterTable: renderBody(tokens.slice(index + 1)),
    });
  }
  if (!shortcuts) throw Error('使用帮助缺少标识为 shortcuts 的章节');
  return JSON.stringify({ intro: nativeLines(intro), sections, shortcuts }, null, 2) + '\n';
}

function main(): void {
  const source = readFileSync(new URL('../docs/user-guide.md', import.meta.url), 'utf8');
  writeFileSync(new URL('../docs/user-guide.structure.json', import.meta.url), serializeGuide(source));
}

runCli(main, import.meta.main);
