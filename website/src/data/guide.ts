import { compiledContent, getHeadings, rawContent } from '../../../docs/user-guide.md';

// 已公开的链接保留原锚点，新章节可直接使用 Astro 生成的锚点。
const sectionIds = new Map([
  ['开始排盘', 'start'],
  ['保存与打开草稿', 'save'],
  ['草稿批注', 'comments'],
  ['标注与图片', 'annotate'],
  ['快捷键', 'shortcuts'],
  ['设置与退出', 'help'],
]);

/** 保留 Astro 生成的 Markdown 正文，按二级标题套用官网现有的章节布局。 */
export async function guideSections() {
  const [, ...parts] = (await compiledContent()).split(/<h2\b[^>]*\bid="([^"]+)"[^>]*>[\s\S]*?<\/h2>/gu);
  const bodies = new Map<string, string>();
  for (let index = 0; index < parts.length; index += 2) {
    bodies.set(parts[index], parts[index + 1]);
  }
  return getHeadings().filter(({ depth }) => depth === 2).map(({ text, slug }) => {
    const id = sectionIds.get(text) ?? slug;
    const body = bodies.get(slug);
    if (body === undefined) throw new Error(`找不到使用指南章节 ${text}`);
    const [beforeTable, afterTable] = id === 'shortcuts'
      ? body.split(/<table\b[\s\S]*?<\/table>/u)
      : [body];
    return { id, title: text, body: beforeTable, afterTable };
  });
}

/** 用共享帮助的三列表格生成官网指南和体验页的快捷键。 */
function readShortcutTable() {
  const section = rawContent().split(/^## /mu).find(part => /^快捷键\r?\n/u.test(part));
  if (!section) throw new Error('使用指南缺少快捷键章节');
  const [headings, , ...rows] = section.split(/\r?\n/u)
    .filter(line => line.startsWith('|'))
    .map(line => line.split('|').slice(1, -1).map(cell => cell.trim()));
  if (!headings || headings.length !== 3 || rows.length === 0 || rows.some(row => row.length !== 3)) {
    throw new Error('使用指南的快捷键表格需要操作与两个平台列');
  }
  return { headings, rows };
}

export const guideShortcuts = readShortcutTable();
