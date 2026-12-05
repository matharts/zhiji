import { readFileSync, statSync } from 'node:fs';
import { extname, relative, resolve, sep } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { files } from '../checks/context.ts';

const PUBLIC_ROUTES = ['/', '/download/', '/experience/', '/features/', '/guide/', '/one-screen/'];
const ASSET_TYPES = new Map<string, readonly string[]>([
  ['.js', ['text/javascript', 'application/javascript']],
  ['.mjs', ['text/javascript', 'application/javascript']],
  ['.css', ['text/css']],
  ['.woff', ['font/woff', 'application/font-woff']],
  ['.woff2', ['font/woff2']],
]);
const REDIRECT = new Set([301, 302, 303, 307, 308]);
const RETRYABLE = new Set([408, 429, 500, 502, 503, 504, 522, 524]);

interface Probe {
  path: string;
  canonical: string;
  file: string;
  mediaTypes: readonly string[];
}

/** 从构建目录生成发布清单，目录页同时检查省略斜杠和显式 index 的入口。 */
export function websiteDeploymentManifest(directory: string): Probe[] {
  const root = resolve(directory);
  const pages = new Set<string>();
  const probes: Probe[] = [];
  for (const file of [...files(root)].sort()) {
    const path = '/' + relative(root, file).split(sep).map(encodeURIComponent).join('/');
    if (path.endsWith('/index.html')) {
      const canonical = path.slice(0, -'index.html'.length);
      if (statSync(file).size === 0) throw Error(`Empty public page in website build: ${canonical}`);
      pages.add(canonical);
      const aliases = canonical === '/' ? [canonical, path] : [canonical, canonical.slice(0, -1), path];
      for (const alias of aliases) {
        probes.push({ path: alias, canonical, file, mediaTypes: ['text/html'] });
      }
    } else {
      const mediaTypes = ASSET_TYPES.get(extname(file));
      if (mediaTypes) probes.push({ path, canonical: path, file, mediaTypes });
    }
  }
  const missing = PUBLIC_ROUTES.filter(path => !pages.has(path));
  if (missing.length) throw Error(`Missing public routes in website build: ${missing.join(', ')}`);
  return probes;
}

/** 使用与浏览器一致的 GET 回读；短暂网络或 CDN 错误可以在截止前重试。 */
async function get(url: URL, signal: AbortSignal): Promise<Response> {
  for (let attempt = 0; ; attempt++) {
    signal.throwIfAborted();
    const response = await fetch(url, {
      headers: { 'cache-control': 'no-cache' },
      redirect: 'manual',
      signal,
    }).catch(error => {
      if (attempt === 3 || signal.aborted) throw error;
    });
    if (response && (attempt === 3 || !RETRYABLE.has(response.status))) return response;
    await response?.body?.cancel();
    await delay(250 * 2 ** attempt, undefined, { signal });
  }
}

/** 只允许同站跳转，最终地址必须是清单中的入口或该入口的规范地址。 */
async function publishedResponse(origin: URL, probe: Probe): Promise<{ url: URL; response: Response }> {
  let url = new URL(probe.path, origin);
  const signal = AbortSignal.timeout(30_000);
  for (let hops = 0; hops <= 5; hops++) {
    const response = await get(url, signal);
    if (!REDIRECT.has(response.status)) return { url, response };
    const location = response.headers.get('location');
    await response.body?.cancel();
    if (!location) throw Error(`HTTP ${response.status} has no redirect location`);
    url = new URL(location, url);
    if (url.origin !== origin.origin || url.username || url.password) throw Error(`redirect leaves the website: ${url}`);
  }
  throw Error('too many redirects');
}

/** 验证状态、最终地址、MIME 和解压后的内容与构建产物相符。 */
async function verifyProbe(origin: URL, probe: Probe): Promise<void> {
  const { url, response } = await publishedResponse(origin, probe);
  try {
    if (response.status !== 200) throw Error(`HTTP ${response.status} at ${url.pathname}`);
    if (url.search || url.hash || (url.pathname !== probe.path && url.pathname !== probe.canonical)) {
      throw Error(`unexpected final URL ${url}`);
    }
    const type = response.headers.get('content-type')?.split(';', 1)[0].trim().toLowerCase();
    if (!type || !probe.mediaTypes.includes(type)) {
      throw Error(`expected MIME ${probe.mediaTypes.join(' or ')}, received ${type ?? '(missing)'}`);
    }
    const actual = Buffer.from(await response.arrayBuffer());
    if (!actual.equals(readFileSync(probe.file))) throw Error('content differs from the current build');
  } finally {
    if (!response.bodyUsed) await response.body?.cancel();
  }
}

/** 限制并发，并汇总全部失败路径供部署日志定位。 */
export async function verifyPublishedWebsite(directory: string, address: string): Promise<number> {
  const origin = new URL(address);
  const localPreview = origin.protocol === 'http:' && ['localhost', '127.0.0.1', '[::1]'].includes(origin.hostname);
  if ((!localPreview && origin.protocol !== 'https:') || origin.href !== origin.origin + '/') {
    throw Error('Expected an HTTPS website origin or an HTTP loopback preview origin');
  }
  const probes = websiteDeploymentManifest(directory);
  const failures: string[] = [];
  for (let index = 0; index < probes.length; index += 6) {
    const batch = probes.slice(index, index + 6);
    const results = await Promise.allSettled(batch.map(probe => verifyProbe(origin, probe)));
    results.forEach((result, offset) => {
      if (result.status === 'rejected') {
        const error = result.reason;
        failures.push(`  ${batch[offset].path}: ${error instanceof Error ? error.message : error}`);
      }
    });
  }
  if (failures.length) throw Error(`Website deployment verification failed:\n${failures.join('\n')}`);
  return probes.length;
}

if (import.meta.main) {
  const [directory, address, extra] = process.argv.slice(2);
  try {
    if (!directory || !address || extra) {
      throw Error('Usage: node tools/release/verify-website.ts <dist> <origin|--manifest>');
    }
    if (address === '--manifest') {
      console.log(websiteDeploymentManifest(directory).map(probe => probe.path).join('\n'));
    } else {
      const count = await verifyPublishedWebsite(directory, address);
      console.log(`Verified ${count} public website paths against the current build.`);
    }
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  }
}
