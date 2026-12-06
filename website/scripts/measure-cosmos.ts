import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { extname, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, type Browser, type Page } from "playwright";

const viewports = [
    { width: 1366, height: 768 },
    { width: 3840, height: 2160 },
    { width: 6016, height: 3384 },
];
const offsets = [0, 8, 16, 24, 32, 24, 16, 8];
const firstWarmups = 3;
const firstSamples = 12;
const resizeWarmups = 4;
const resizeSamples = 24;

interface Draw {
    start: number;
    elapsed: number;
    haze: number;
    width: number;
    height: number;
}

interface Probe {
    draws: Draw[];
    frames: number[];
    resizes: number[];
    restored: boolean;
    heroPhases: string[];
}

declare global {
    interface Window {
        cosmosMeasurement: Probe;
    }
}

/** 在真实页面脚本执行前计时，保留原 Canvas 绘制与 rAF 逻辑。 */
function installProbe() {
    const probe: Probe = { draws: [], frames: [], resizes: [], restored: false, heroPhases: [] };
    window.cosmosMeasurement = probe;
    let active: Draw | undefined;
    let hazeStart = 0;
    const width = Object.getOwnPropertyDescriptor(HTMLCanvasElement.prototype, "width")!;
    Object.defineProperty(HTMLCanvasElement.prototype, "width", {
        ...width,
        set(this: HTMLCanvasElement, value: number) {
            if (this.hasAttribute("data-cosmos")) {
                const draw = {
                    start: performance.now(), elapsed: 0, haze: 0,
                    width: innerWidth, height: innerHeight,
                };
                active = draw;
                queueMicrotask(() => {
                    draw.elapsed = performance.now() - draw.start;
                    probe.draws.push(draw);
                    active = undefined;
                });
            }
            width.set!.call(this, value);
        },
    });
    const bitmap = CanvasRenderingContext2D.prototype;
    const createImage = bitmap.createImageData;
    bitmap.createImageData = function (this: CanvasRenderingContext2D, ...args: Parameters<typeof bitmap.createImageData>) {
        if (active) hazeStart = performance.now();
        return Reflect.apply(createImage, this, args) as ImageData;
    } as typeof bitmap.createImageData;
    const putImage = bitmap.putImageData;
    bitmap.putImageData = function (this: CanvasRenderingContext2D, ...args: Parameters<typeof bitmap.putImageData>) {
        if (active) active.haze = performance.now() - hazeStart;
        return Reflect.apply(putImage, this, args);
    } as typeof bitmap.putImageData;
    /** 记录实际浏览器的帧时间戳，供独立计算帧间隔。 */
    const frame = (time: number) => {
        probe.frames.push(time);
        requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
    addEventListener("resize", () => probe.resizes.push(performance.now()));
    addEventListener("pageshow", event => { probe.restored ||= event.persisted; });
    new MutationObserver(records => {
        for (const { target } of records) {
            if (!(target instanceof HTMLElement) || !target.matches("[data-hero-art]")) continue;
            const phase = target.dataset.scenePhase;
            if (phase && phase !== probe.heroPhases.at(-1)) probe.heroPhases.push(phase);
        }
    }).observe(document, { subtree: true, attributeFilter: ["data-scene-phase"] });
}

/** 从静态构建目录提供网页和资源，绑定回环地址与临时端口。 */
async function startSite(directory: string) {
    const types: Record<string, string> = {
        ".html": "text/html; charset=utf-8",
        ".css": "text/css",
        ".js": "text/javascript",
        ".webp": "image/webp",
        ".svg": "image/svg+xml",
        ".woff2": "font/woff2",
        ".png": "image/png",
    };
    const server = createServer(async (request, response) => {
        const url = new URL(request.url ?? "/", "http://localhost");
        const file = resolve(directory, "." + (url.pathname.endsWith("/") ? url.pathname + "index.html" : url.pathname));
        if (!file.startsWith(directory + sep)) {
            response.writeHead(404).end();
            return;
        }
        try {
            const bytes = await readFile(file);
            response.writeHead(200, { "content-type": types[extname(file)] ?? "application/octet-stream" }).end(bytes);
        } catch {
            response.writeHead(404).end();
        }
    });
    await new Promise<void>((ready, reject) => server.once("error", reject).listen(0, "127.0.0.1", ready));
    return {
        origin: `http://127.0.0.1:${(server.address() as AddressInfo).port}`,
        /** 释放当前测量用的回环服务。 */
        close() {
            server.close();
            server.closeAllConnections();
        },
    };
}

/** 汇总向上取整百分位，拒绝空的测量样本。 */
function percentiles(values: number[]) {
    assert.ok(values.length);
    const sorted = values.toSorted((left, right) => left - right);
    return [0.5, 0.95].map(percent => Number(sorted[Math.ceil(sorted.length * percent) - 1].toFixed(2)));
}

/** 计算相邻浏览器时间戳的间隔。 */
function intervals(timestamps: number[]) {
    return timestamps.slice(1).map((time, index) => time - timestamps[index]);
}

/** 等待浏览器真实调度下一帧。 */
async function frame(page: Page) {
    await page.evaluate(() => new Promise<void>(done => requestAnimationFrame(() => done())));
}

/** 取相同视口 Canvas 像素哈希，读回放在性能采样之后。 */
async function raster(page: Page) {
    return page.locator("canvas[data-cosmos]").evaluate(async element => {
        const canvas = element as HTMLCanvasElement;
        const bytes = canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height).data;
        const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
        return {
            width: canvas.width,
            height: canvas.height,
            sha256: Array.from(digest, value => value.toString(16).padStart(2, "0")).join(""),
        };
    });
}

/** 像素检查使用固定的 Canvas 读回路径，避免 Chromium 在多次读回后切换后端。 */
function preferStableReadback() {
    const getContext = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function (
        this: HTMLCanvasElement,
        mode: string,
        settings?: CanvasRenderingContext2DSettings,
    ) {
        if (mode === "2d" && this.hasAttribute("data-cosmos")) {
            return Reflect.apply(getContext, this, [mode, { ...settings, willReadFrequently: true }]);
        }
        return Reflect.apply(getContext, this, [mode, settings]);
    } as typeof getContext;
}

/** 在完整页面记录首次星空绘图及跨 rAF 的连续 CSS 视口修改。 */
async function profile(browser: Browser, origin: string, pathname: string, viewport: typeof viewports[number], dpr: number) {
    const page = await browser.newPage({ viewport, deviceScaleFactor: dpr, reducedMotion: "reduce" });
    try {
        await page.addInitScript(installProbe);
        await page.route("**/*", route =>
            new URL(route.request().url()).origin === origin ? route.continue() : route.abort());
        const first = [];
        for (let index = 0; index < firstWarmups + firstSamples; index += 1) {
            await page.goto(origin + pathname, { waitUntil: "load" });
            await page.waitForFunction(() => window.cosmosMeasurement.draws.length > 0);
            const sample = await page.evaluate(() => window.cosmosMeasurement.draws[0]);
            if (index >= firstWarmups) first.push(sample);
        }
        for (let index = 0; index < 12; index += 1) await frame(page);
        const idleFrames = await page.evaluate(() => window.cosmosMeasurement.frames.slice(-12));
        let start = { draws: 0, frames: 0, resizes: 0 };
        for (let index = 0; index < resizeWarmups + resizeSamples; index += 1) {
            if (index === resizeWarmups) {
                start = await page.evaluate(() => {
                    const { draws, frames, resizes } = window.cosmosMeasurement;
                    return { draws: draws.length, frames: frames.length - 1, resizes: resizes.length };
                });
            }
            const offset = offsets[index % offsets.length];
            await page.setViewportSize({ width: viewport.width + offset, height: viewport.height + offset / 2 });
            await frame(page);
        }
        await frame(page);
        const resize = await page.evaluate(from => {
            const { draws, frames, resizes } = window.cosmosMeasurement;
            return { draws: draws.slice(from.draws), frames: frames.slice(from.frames), events: resizes.slice(from.resizes) };
        }, start);
        assert.ok(resize.draws.length >= resizeSamples - 1 && resize.draws.length <= resizeSamples);
        await page.setViewportSize(viewport);
        await page.waitForFunction(({ width, height }) => {
            const last = window.cosmosMeasurement.draws.at(-1);
            return last?.width === width && last.height === height;
        }, viewport);
        const final = await raster(page);
        assert.equal(final.width, Math.round(viewport.width * Math.min(dpr, 1.5)));
        assert.equal(final.height, Math.round(viewport.height * Math.min(dpr, 1.5)));
        return {
            pathname, viewport, dpr,
            idleFrameMs: percentiles(intervals(idleFrames)),
            firstDrawMs: percentiles(first.map(draw => draw.elapsed)),
            firstHazeMs: percentiles(first.map(draw => draw.haze)),
            firstDrawStartMs: percentiles(first.map(draw => draw.start)),
            resizeDraws: resize.draws.length,
            resizeEvents: resize.events.length,
            resizeDrawMs: percentiles(resize.draws.map(draw => draw.elapsed)),
            resizeHazeMs: percentiles(resize.draws.map(draw => draw.haze)),
            resizeFrameMs: percentiles(intervals(resize.frames)),
            resizeEventGapMs: percentiles(intervals(resize.events)),
            raster: final,
        };
    } finally {
        await page.close();
    }
}

/** 验证真实后退恢复、DPR、星空像素稳定与首页入场动效。 */
async function checkBehavior(browser: Browser, origin: string) {
    const page = await browser.newPage({ viewport: viewports[0], deviceScaleFactor: 2, reducedMotion: "no-preference" });
    try {
        await page.addInitScript(installProbe);
        await page.addInitScript(preferStableReadback);
        await page.route("**/*", route =>
            new URL(route.request().url()).origin === origin ? route.continue() : route.abort());
        await page.goto(origin + "/");
        await page.waitForFunction(() => window.cosmosMeasurement.heroPhases.length > 1);
        const hero = await page.evaluate(() => ({
            phases: window.cosmosMeasurement.heroPhases,
            webGpuAvailable: Boolean(navigator.gpu),
            webGpuReady: Boolean(document.querySelector("[data-hero-art].is-ready")),
        }));
        await page.goto(origin + "/guide/");
        await page.waitForFunction(() => window.cosmosMeasurement.draws.length > 0);
        const initial = await raster(page);
        const before = await page.evaluate(() => window.cosmosMeasurement.draws.length);
        await page.goto(origin + "/features/");
        await page.goBack({ waitUntil: "commit" });
        await frame(page);
        const restored = await page.evaluate(() => ({
            hit: window.cosmosMeasurement.restored,
            draws: window.cosmosMeasurement.draws.length,
            reasons: Reflect.get(performance.getEntriesByType("navigation")[0], "notRestoredReasons"),
        }));
        assert.ok(restored.hit, `BFCache miss: ${JSON.stringify(restored.reasons)}`);
        assert.equal(restored.draws, before + 1);
        assert.deepEqual(await raster(page), initial);
        const viewport = { width: 1402, height: 810 };
        await page.setViewportSize(viewport);
        await page.waitForFunction(() => (window.cosmosMeasurement.draws.at(-1)?.width ?? 0) === 1402);
        const resized = await raster(page);
        assert.equal(resized.width, viewport.width * 1.5);
        assert.equal(resized.height, viewport.height * 1.5);
        return { hero, bfcacheRestored: true, initial, resized };
    } finally {
        await page.close();
    }
}

const directory = resolve(process.argv[2] ?? fileURLToPath(new URL("../dist", import.meta.url)));
const mode = process.argv[3] ?? "--timing-only";
assert.ok(mode === "--timing-only" || mode === "--behavior-only");
const behaviorOnly = mode === "--behavior-only";
const site = await startSite(directory);
try {
    const browser = await chromium.launch({
        headless: true,
        ignoreDefaultArgs: ["--disable-back-forward-cache"],
        ...(behaviorOnly ? { channel: "chromium", args: ["--enable-unsafe-webgpu"] } : {}),
    });
    try {
        const results = [];
        if (!behaviorOnly) {
            for (const pathname of ["/", "/guide/"]) {
                for (const viewport of viewports) results.push(await profile(browser, site.origin, pathname, viewport, 1));
            }
            results.push(await profile(browser, site.origin, "/", viewports[0], 2));
        }
        const behavior = behaviorOnly ? await checkBehavior(browser, site.origin) : undefined;
        console.log(JSON.stringify({ browser: browser.version(), results, behavior }, null, 2));
    } finally {
        await browser.close();
    }
} finally {
    site.close();
}
