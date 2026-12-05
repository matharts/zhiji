import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test, { type TestContext } from 'node:test';
import { verifyPublishedWebsite, websiteDeploymentManifest } from '../../tools/release/verify-website.ts';

const routes = ['/', '/download/', '/experience/', '/features/', '/guide/', '/one-screen/'];
const script = '/_astro/site.a.js';
const style = '/_astro/site.a.css';
const font = '/fonts/zhiji-name.woff2';

/** 给每个路由写入不同内容，避免一次误跳转碰巧通过字节比较。 */
function build(t: TestContext): string {
  const directory = mkdtempSync(join(tmpdir(), 'zhiji-website-release-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  for (const path of [...routes.map(route => route + 'index.html'), script, style, font]) {
    const destination = join(directory, path);
    mkdirSync(dirname(destination), { recursive: true });
    writeFileSync(destination, `build output for ${path}`);
  }
  return directory;
}

interface Override {
  status?: number;
  location?: string;
  type?: string;
  body?: string;
}

/** 从构建清单提供本地响应，可单独模拟线上缓存、MIME、状态和跳转。 */
async function preview(t: TestContext, directory: string, overrides = new Map<string, Override>()) {
  const manifest = new Map(websiteDeploymentManifest(directory).map(probe => [probe.path, probe]));
  const visited = new Map<string, string | undefined>();
  const server = createServer((request, response) => {
    const path = new URL(request.url ?? '/', 'http://localhost').pathname;
    visited.set(path, request.headers['cache-control']);
    const probe = manifest.get(path);
    if (!probe) return response.writeHead(404).end();
    const override = overrides.get(path);
    if (override?.location) {
      return response.writeHead(302, { location: override.location }).end();
    }
    response.writeHead(override?.status ?? 200, {
      'content-type': override?.type ?? `${probe.mediaTypes[0]}; charset=utf-8`,
    }).end(override?.body ?? readFileSync(probe.file));
  });
  await new Promise<void>((ready, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', ready);
  });
  t.after(() => {
    server.closeAllConnections();
    server.close();
  });
  return { origin: `http://127.0.0.1:${(server.address() as AddressInfo).port}`, visited };
}

test('发布清单覆盖公开页面、两种别名及构建资源，并接受同页规范跳转', async t => {
  const directory = build(t);
  const { origin, visited } = await preview(t, directory, new Map([['/guide', { location: '/guide/' }]]));
  assert.equal(await verifyPublishedWebsite(directory, origin), 20);
  for (const route of routes) {
    assert.equal(visited.get(route), 'no-cache');
    assert.equal(visited.get(route + 'index.html'), 'no-cache');
    if (route !== '/') assert.equal(visited.get(route.slice(0, -1)), 'no-cache');
  }
  for (const asset of [script, style, font]) assert.equal(visited.get(asset), 'no-cache');
});

test('部署探针指出缺页、旧缓存、错误 MIME 和不匹配的最终地址', async t => {
  const directory = build(t);
  const { origin } = await preview(t, directory, new Map([
    ['/features/', { status: 404 }],
    ['/guide/', { body: 'old cached article' }],
    [script, { type: 'text/html' }],
    ['/one-screen', { location: '/download/' }],
    ['/experience/index.html', { location: 'https://example.invalid/experience/' }],
  ]));
  await assert.rejects(verifyPublishedWebsite(directory, origin), error => {
    const message = (error as Error).message;
    assert.match(message, /\/features\/: HTTP 404/u);
    assert.match(message, /\/guide\/: content differs from the current build/u);
    assert.match(message, /\/_astro\/site\.a\.js: expected MIME .*received text\/html/u);
    assert.match(message, /\/one-screen: unexpected final URL .*\/download\//u);
    assert.match(message, /\/experience\/index\.html: redirect leaves the website/u);
    return true;
  });
});

test('构建缺少公开页时在部署前给出缺失路由', t => {
  const directory = build(t);
  rmSync(join(directory, 'guide', 'index.html'));
  assert.throws(() => websiteDeploymentManifest(directory), /Missing public routes.*\/guide\//u);
});
