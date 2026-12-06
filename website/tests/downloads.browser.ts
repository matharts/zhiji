import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { extname, resolve, sep } from 'node:path';
import test from 'node:test';
import { chromium, type Page } from 'playwright';
import { publicBetaRelease, releaseLabel } from '../src/scripts/release.ts';

const dist = resolve(import.meta.dirname, '../dist');
const assets = publicBetaRelease ? Object.values(publicBetaRelease.groups).flat() : [];
const releaseApi = 'https://api.github.com/repos/matharts/zhiji/releases/latest';
const releaseRoot = 'https://github.com/matharts/zhiji/releases/download/';
const stableName = 'zhiji-99.0.0-macos-arm64.zip';
const stableUrl = releaseRoot + 'v99.0.0/' + stableName;

declare global {
  interface Window {
    releaseStaleArchitecture?: () => void;
  }
}

/** 从构建目录提供真实页面和脚本，禁止取用目录外的文件及外网资源。 */
async function withSite(javaScriptEnabled: boolean, check: (page: Page, origin: string) => Promise<void>): Promise<void> {
  const server = createServer(async (request, response) => {
    const path = new URL(request.url ?? '/', 'http://localhost').pathname;
    const file = resolve(dist, '.' + (path.endsWith('/') ? path + 'index.html' : path));
    if (!file.startsWith(dist + sep)) {
      response.writeHead(404).end();
      return;
    }
    try {
      const types: Record<string, string> = {
        '.html': 'text/html; charset=utf-8',
        '.css': 'text/css',
        '.js': 'text/javascript',
        '.svg': 'image/svg+xml',
        '.woff2': 'font/woff2',
        '.png': 'image/png',
      };
      const bytes = await readFile(file);
      response.writeHead(200, { 'content-type': types[extname(file)] ?? 'application/octet-stream' }).end(bytes);
    } catch {
      response.writeHead(404).end();
    }
  });
  await new Promise<void>(ready => server.listen(0, '127.0.0.1', ready));
  const origin = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  try {
    const browser = await chromium.launch();
    try {
      const page = await browser.newPage({ javaScriptEnabled, reducedMotion: 'reduce' });
      page.setDefaultTimeout(4000);
      await page.route('**/*', route => new URL(route.request().url()).origin === origin ? route.continue() : route.abort());
      await check(page, origin);
    } finally {
      await browser.close();
    }
  } finally {
    server.close();
    server.closeAllConnections();
  }
}

test('无脚本时首页和次页可到达公开测试版安装包', { skip: !assets.length, timeout: 15000 }, async () => {
  await withSite(false, async (page, origin) => {
    for (const path of ['/', '/guide/']) {
      await page.goto(origin + path);
      await page.locator('a[href="/download/"]:visible').first().click();
      assert.equal(new URL(page.url()).pathname, '/download/');
    }
    const links = await page.locator(`a[href^="${releaseRoot}"]:visible`).evaluateAll(anchors =>
      anchors.map(anchor => anchor.getAttribute('href')).sort());
    assert.deepEqual(links, assets.map(asset => asset.url).sort());
    if (publicBetaRelease?.groups.macos.length) {
      assert.equal(await page.locator('[data-macos-signing-note]').isVisible(), true);
    }
  });
});

test('官网指南在无脚本时保留公开锚点并显示桌面帮助内容', { timeout: 15000 }, async () => {
  await withSite(false, async (page, origin) => {
    await page.goto(origin + '/guide/');
    for (const id of ['start', 'view', 'annotate', 'save', 'comments', 'export', 'shortcuts', 'help']) {
      assert.equal(await page.locator(`#${id}`).count(), 1);
      await page.locator(`.document-nav a[href="#${id}"]`).click();
      assert.equal(new URL(page.url()).hash, `#${id}`);
    }
    assert.equal(await page.getByRole('heading', { name: '草稿批注', exact: true }).isVisible(), true);
    assert.equal(await page.locator('#shortcuts table').count(), 1);
    const shortcutNote = page.locator('#shortcuts table + p')
      .filter({ hasText: '撤销和重做在文字或颜色编辑时遵循当前编辑状态' });
    assert.equal(await shortcutNote.count(), 1);
    const shortcuts = page.locator('#shortcuts tbody tr');
    assert.equal(await shortcuts.filter({ hasText: '取消当前操作或关闭弹层' }).count(), 1);
    assert.equal(await shortcuts.filter({ hasText: '重做标注' }).getByText('或').count(), 1);
    const expected = await shortcuts.filter({ hasText: /保存草稿|导出图片|撤销标注/u }).allTextContents();
    assert.equal(expected.length, 3);

    await page.goto(origin + '/experience/');
    assert.deepEqual(await page.locator('.desktop-keys tbody tr').allTextContents(), expected);
  });
});

test('旧架构检测结果不能覆盖已到达的正式版直链', {
  skip: !publicBetaRelease?.groups.macos.length,
  timeout: 15000,
}, async () => {
  await withSite(true, async (page, origin) => {
    const pending = Promise.withResolvers<void>();
    await page.addInitScript(() => {
      let calls = 0;
      Object.defineProperty(navigator, 'userAgentData', {
        value: {
          platform: 'macOS',
          mobile: false,
          getHighEntropyValues() {
            const hints = { architecture: 'arm', bitness: '64' };
            if (++calls > 1) return Promise.resolve(hints);
            return new Promise(resolve => {
              window.releaseStaleArchitecture = () => resolve(hints);
            });
          },
        },
      });
    });
    await page.route(releaseApi, async route => {
      await pending.promise;
      await route.fulfill({
        json: { tag_name: 'v99.0.0', assets: [{ name: stableName, browser_download_url: stableUrl }] },
      }).catch(() => {});
    });
    try {
      await page.goto(origin + '/');
      await page.waitForFunction(() => typeof window.releaseStaleArchitecture === 'function');
      pending.resolve();
      await page.waitForSelector(`[data-recommended-download][href="${stableUrl}"]`);
      await page.evaluate(async () => {
        window.releaseStaleArchitecture?.();
        await new Promise<void>(done => requestAnimationFrame(() => done()));
      });
      assert.equal(await page.locator('[data-recommended-download]').getAttribute('href'), stableUrl);
      assert.equal(await page.locator('[data-macos-first-open]').isVisible(), false);
    } finally {
      pending.resolve();
    }
  });
});

test('首页和下载页共同按目标提供正式版或测试版', { timeout: 25000 }, async () => {
  const beta = publicBetaRelease;
  assert.ok(beta);
  const intel = beta.groups.macos.find(asset => asset.name.includes('x86_64'));
  assert.ok(intel);
  const betaVersion = releaseLabel(beta.version);
  const stableVersion = '最新正式版 v99.0.0';
  await withSite(true, async (page, origin) => {
    await page.addInitScript(() => {
      const device = new URLSearchParams(location.search).get('device');
      const platform = device === 'windows' ? 'Windows' : device === 'linux' ? 'Linux' : 'macOS';
      Object.defineProperty(navigator, 'userAgentData', {
        value: {
          platform,
          mobile: false,
          async getHighEntropyValues() {
            return { architecture: device === 'apple' ? 'arm' : 'x86', bitness: '64' };
          },
        },
      });
    });
    let stableAvailable = true;
    await page.route(releaseApi, route => stableAvailable
      ? route.fulfill({ json: { tag_name: 'v99.0.0', assets: [{ name: stableName, browser_download_url: stableUrl }] } })
      : route.fulfill({ status: 503 }));

    for (const [device, url] of [
      ['apple', stableUrl],
      ['intel', intel.url],
      ['windows', beta.groups.windows[0].url],
      ['linux', beta.groups.linux[0].url],
    ]) {
      const response = page.waitForResponse(releaseApi);
      await page.goto(`${origin}/?device=${device}`);
      await (await response).finished();
      await page.evaluate(() => new Promise<void>(resolve =>
        requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
      await page.waitForSelector(`[data-recommended-download][href="${url}"]`);
      assert.equal(await page.locator('[data-release-version]').textContent(), device === 'apple' ? stableVersion : betaVersion);
      assert.equal(await page.locator('[data-macos-first-open]').isVisible(), device === 'intel');
    }

    await page.goto(origin + '/download/?device=apple#platform-macos');
    await page.waitForSelector(`#download-macos a[href="${stableUrl}"]`);
    assert.match(await page.locator(`#download-macos a[href="${stableUrl}"]`).innerText(), /最新正式版 v99\.0\.0/u);
    assert.ok((await page.locator(`#download-macos a[href="${intel.url}"]`).innerText()).includes(betaVersion));
    assert.equal(await page.locator('[data-macos-signing-note]').isVisible(), true);
    for (const platform of ['windows', 'linux'] as const) {
      await page.locator(`[data-select-platform="${platform}"]`).click();
      const links = page.locator(`#download-${platform} [data-assets] a:visible`);
      assert.deepEqual(await links.evaluateAll(anchors => anchors.map(anchor => anchor.getAttribute('href'))),
        beta.groups[platform].map(asset => asset.url));
      assert.ok((await links.allTextContents()).every(label => label.includes(betaVersion)));
    }

    stableAvailable = false;
    const response = page.waitForResponse(releaseApi);
    await page.goto(origin + '/download/?device=apple&release=unavailable#platform-macos');
    assert.equal((await response).status(), 503);
    const links = page.locator('#download-macos [data-assets] a:visible');
    assert.deepEqual(await links.evaluateAll(anchors => anchors.map(anchor => anchor.getAttribute('href'))),
      beta.groups.macos.map(asset => asset.url));
    assert.equal(await page.locator('[data-release-status]').textContent(), betaVersion);
  });
});

test('v0.1.1 的 Mac 下载面板按芯片提供 ZIP，并说明临时签名', { timeout: 15000 }, async () => {
  const tag = 'v0.1.1';
  const files = [
    'zhiji-0.1.1-macos-aarch64.app.tar.gz', 'zhiji-0.1.1-macos-x86_64.app.tar.gz',
    'zhiji-0.1.1-macos-arm64.zip', 'zhiji-0.1.1-macos-x86_64.zip',
  ];
  const url = (name: string) => releaseRoot + tag + '/' + name;
  await withSite(true, async (page, origin) => {
    await page.route(releaseApi, route => route.fulfill({
      json: { tag_name: tag, assets: files.map(name => ({ name, browser_download_url: url(name) })) },
    }));
    await page.addInitScript(() => Object.defineProperty(navigator, 'userAgentData', {
      value: { platform: 'macOS', mobile: false, getHighEntropyValues: async () => ({ architecture: 'arm', bitness: '64' }) },
    }));
    await page.goto(origin);
    await page.waitForSelector(`[data-recommended-download][href="${url(files[2])}"]`);
    assert.equal(await page.locator('[data-macos-first-open]').isVisible(), true);

    await page.goto(origin + '/download/#platform-macos');
    const panel = page.locator('#download-macos');
    await panel.locator(`a[href="${url(files[2])}"]`).waitFor();
    const links = panel.locator('[data-assets] a');
    assert.deepEqual(await links.evaluateAll(items => items.map(link => link.getAttribute('href'))),
      files.slice(2).map(url));
    const note = panel.locator('[data-macos-signing-note]');
    assert.equal(await note.isVisible(), true);
    assert.match(await note.innerText(), /v0\.1\.1.*临时签名，未经 Apple 公证/u);
  });
});
