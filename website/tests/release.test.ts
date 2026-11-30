import test from "node:test";
import assert from "node:assert/strict";
import { fetchLatestRelease, loadDownloadRelease, publicBetaRelease, releaseLabel, type ReleaseResult } from "../src/scripts/release.ts";

// 未发布、服务器错误和离线分别返回对应状态，不把网络失败当作尚未发布。
test("release lookup distinguishes an unpublished release from a failed request", async () => {
    assert.deepEqual(await fetchLatestRelease(async () => new Response(null, { status: 404 })), { state: "unpublished" });
    assert.deepEqual(await fetchLatestRelease(async () => new Response(null, { status: 503 })), { state: "unavailable" });
    assert.deepEqual(await fetchLatestRelease(async () => { throw new Error("offline"); }), { state: "unavailable" });
});

// 请求尚未完成时已展示测试版，正式版到达后只使用可识别的项目资产。
test("downloads show the beta immediately and switch to a usable stable release", async () => {
    const rendered: ReleaseResult[] = [];
    const request = Promise.withResolvers<Response>();
    const refresh = loadDownloadRelease(release => rendered.push(release), () => request.promise);
    assert.deepEqual(rendered, [publicBetaRelease]);
    request.resolve(new Response(
        JSON.stringify({
            tag_name: "v1.0.0",
            assets: [
                { name: "ziwei-macos.dmg", browser_download_url: "https://github.com/matharts/zhiji/releases/download/v1.0.0/ziwei-macos.dmg" },
                { name: "other.exe", browser_download_url: "https://example.com/other.exe" },
            ],
        }), { status: 200 },
    ));
    await refresh;
    assert.equal(rendered.length, 2);
    const result = rendered[1];
    assert.ok(result.state === "published");
    assert.equal(result.channel, "stable");
    assert.equal(releaseLabel(result), "最新正式版 v1.0.0");
    assert.equal(result.tag, "v1.0.0");
    assert.equal(result.groups.macos.length, 1);
    assert.deepEqual(result.groups.windows, []);
});

// 正式版尚未上线、没有受支持的安装包或 API 不可达时，保留测试版。
test("website offers the public beta when the stable release cannot be loaded", async () => {
    for (const response of [new Response(null, { status: 404 }), new Response(null, { status: 503 }),
        new Response(JSON.stringify({ tag_name: "v1.0.0", assets: [] }))]) {
        const rendered: ReleaseResult[] = [];
        await loadDownloadRelease(release => rendered.push(release), async () => response);
        assert.equal(rendered.length, 1);
        const result = rendered[0];
        assert.ok(result?.state === "published");
        assert.equal(result.channel, "beta");
        assert.match(releaseLabel(result), /^公开测试版 /);
        assert.equal(result.groups.macos.length, 2);
        assert.equal(result.groups.windows.length, 1);
        assert.equal(result.groups.linux.length, 2);
        for (const asset of Object.values(result.groups).flat()) {
            assert.equal(new URL(asset.url).pathname, `/matharts/zhiji/releases/download/${result.tag}/${asset.name}`);
        }
    }
});
