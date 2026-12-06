import { existsSync, readFileSync } from 'node:fs';
import { join, posix } from 'node:path';
import GitHubSlugger from 'github-slugger';
import { marked, Parser, type Tokens } from 'marked';
import { parseFragment, type DefaultTreeAdapterTypes } from 'parse5';

const markdownFile = /\.(?:md|markdown)$/iu;
const externalUrl = /^(?:[a-z][a-z0-9+.-]*:|\/\/)/iu;

type Document = {
  links: Set<string>;
  anchors: Set<string>;
};

function* htmlNodes(node: DefaultTreeAdapterTypes.Node): Generator<DefaultTreeAdapterTypes.Node> {
  yield node;
  if ('childNodes' in node) {
    for (const child of node.childNodes) yield* htmlNodes(child);
  }
}

function* sourceUrls(value: string): Generator<string> {
  let rest = value;
  // URL 中可以含逗号，例如 data URL。先读到空白，再跳过宽度或像素密度描述。
  while (rest) {
    const candidate = /^[,\s]*(\S+)([\s\S]*)$/u.exec(rest);
    if (!candidate) break;
    const [, url, afterUrl] = candidate;
    yield url.replace(/,+$/u, '');
    if (url.endsWith(',')) {
      rest = afterUrl;
      continue;
    }
    const separator = afterUrl.indexOf(',');
    rest = separator < 0 ? '' : afterUrl.slice(separator + 1);
  }
}

function parseDocument(content: string): Document {
  const anchors = new Set<string>();
  const links = new Set<string>();
  const slugger = new GitHubSlugger();
  marked.walkTokens(marked.lexer(content), token => {
    if (token.type === 'heading') {
      const heading = token as Tokens.Heading;
      const html = parseFragment(Parser.parseInline(heading.tokens));
      const text = [...htmlNodes(html)].map(node => 'value' in node ? node.value : '').join('');
      anchors.add(slugger.slug(text));
    } else if ((token.type === 'link' || token.type === 'image') && typeof token.href === 'string') {
      links.add(token.href);
    } else if (token.type === 'html') {
      for (const node of htmlNodes(parseFragment(token.raw))) {
        if (!('attrs' in node)) continue;
        for (const { name, value } of node.attrs) {
          if (name === 'id' || (node.tagName === 'a' && name === 'name')) anchors.add(value);
          if (name === 'href' || name === 'src') links.add(value);
          if (name === 'srcset') for (const url of sourceUrls(value)) links.add(url);
        }
      }
    }
  });
  return { anchors, links };
}

function linkTarget(source: string, url: string): { path: string; fragment: string } {
  const fragmentStart = url.indexOf('#');
  const location = fragmentStart < 0 ? url : url.slice(0, fragmentStart);
  const pathname = decodeURIComponent(location.split('?', 1)[0]);
  const fragment = fragmentStart < 0 ? '' : decodeURIComponent(url.slice(fragmentStart + 1));
  if (!pathname) return { path: source, fragment };
  const base = pathname.startsWith('/') ? '.' : posix.dirname(source);
  return { path: posix.join(base, pathname).replace(/\/$/u, ''), fragment };
}

/** 按 Git 路径核对大小写和目录，历史文档仅作为活跃文档的链接目标。 */
export function brokenDocumentationLinks(root: string, repositoryPaths: readonly string[]): string[] {
  const files = new Set(repositoryPaths.filter(path => existsSync(join(root, path))));
  const directories = new Set(['.']);
  for (const file of files) {
    for (let dir = posix.dirname(file); !directories.has(dir); dir = posix.dirname(dir)) {
      directories.add(dir);
    }
  }
  const documents = new Map<string, Document>();
  function document(path: string): Document {
    const cached = documents.get(path);
    if (cached) return cached;
    const parsed = parseDocument(readFileSync(join(root, path), 'utf8'));
    documents.set(path, parsed);
    return parsed;
  }

  const failures: string[] = [];
  for (const path of [...files].sort()) {
    if (!markdownFile.test(path) || path.startsWith('.scratch/')) continue;
    for (const url of document(path).links) {
      if (externalUrl.test(url)) continue;
      const label = `${path} → ${url}`;
      let target: ReturnType<typeof linkTarget>;
      try {
        target = linkTarget(path, url);
      } catch (error) {
        if (!(error instanceof URIError)) throw error;
        failures.push(`${label}（链接编码无效）`);
        continue;
      }
      if (!files.has(target.path) && !directories.has(target.path)) {
        failures.push(`${label}（找不到仓库内目标）`);
      } else if (target.fragment && markdownFile.test(target.path) && files.has(target.path)
        && !document(target.path).anchors.has(target.fragment)) {
        failures.push(`${label}（找不到 Markdown 锚点）`);
      }
    }
  }
  return failures;
}
