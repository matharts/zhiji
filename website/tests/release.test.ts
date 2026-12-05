import test from "node:test";
import assert from "node:assert/strict";
import { fetchLatestRelease, loadDownloadRelease, publicBetaRelease, releaseLabel, releaseOverview, type ReleaseResult } from "../src/scripts/release.ts";
import { recommendedAsset } from "../src/scripts/download-data.ts";

const stableTag = "v1.0.0";
const asset = (name: string, url = `https://github.com/matharts/zhiji/releases/download/${stableTag}/${name}`) =>
    ({ name, browser_download_url: url });

const stableResponse = (...assets: Array<ReturnType<typeof asset>>) =>
    Response.json({ tag_name: stableTag, assets });

async function finalRelease(response: Response) {
    const rendered: ReleaseResult[] = [];
    await loadDownloadRelease(release => rendered.push(release), async () => response);
    const result = rendered.at(-1);
    assert.ok(result?.state === "published");
    return result;
}

// 未发布、服务器错误和离线分别返回对应状态，不把网络失败当作尚未发布。
test("release lookup distinguishes an unpublished release from a failed request", async () => {
    assert.deepEqual(await fetchLatestRelease(async () => new Response(null, { status: 404 })), { state: "unpublished" });
    assert.deepEqual(await fetchLatestRelease(async () => new Response(null, { status: 503 })), { state: "unavailable" });
    assert.deepEqual(await fetchLatestRelease(async () => { throw new Error("offline"); }), { state: "unavailable" });
});

// 正式版只替换已发布的目标，其他架构与系统仍有可用的测试版。
test("downloads keep beta installers for targets missing from a partial stable release", async () => {
    const rendered: ReleaseResult[] = [];
    const request = Promise.withResolvers<Response>();
    const refresh = loadDownloadRelease(release => rendered.push(release), () => request.promise);
    assert.deepEqual(rendered, [publicBetaRelease]);
    request.resolve(stableResponse(
        asset("ziwei-macos-arm64.dmg"),
        asset("other.exe", "https://example.com/other.exe"),
    ));
    await refresh;
    assert.equal(rendered.length, 2);
    const result = rendered[1];
    assert.ok(result.state === "published");
    assert.equal(releaseOverview(result), "提供正式版与公开测试版");
    assert.deepEqual(result.groups.macos.map(installer => [installer.name, releaseLabel(installer.version)]), [
        ["ziwei-macos-arm64.dmg", "最新正式版 v1.0.0"],
        ["zhiji-0.1.0-macos-x86_64.zip", "公开测试版 0.1.0-beta.1"],
    ]);
    assert.deepEqual(result.groups.windows, publicBetaRelease?.groups.windows);
    assert.deepEqual(result.groups.linux, publicBetaRelease?.groups.linux);
});

// 无明确架构的正式版安装包可手选，但不覆盖有明确目标的测试版。
test("unidentified architecture does not displace known beta installers", async () => {
    const result = await finalRelease(stableResponse(asset("zhiji-macos.dmg"), asset("zhiji-setup.exe")));
    assert.deepEqual(result.groups.macos.slice(1), publicBetaRelease?.groups.macos);
    assert.deepEqual(result.groups.windows.slice(1), publicBetaRelease?.groups.windows);
});

// macOS 通用包覆盖两种芯片，Linux 独立替换 AppImage 与系统包。
test("matching stable installers fully replace the beta on all targets", async () => {
    const result = await finalRelease(stableResponse(
        asset("zhiji-macos-universal2.dmg"),
        asset("zhiji-windows-x64.exe"),
        asset("zhiji-linux-amd64.deb"),
        asset("zhiji-linux-x64.AppImage"),
    ));
    assert.equal(releaseOverview(result), "最新正式版 v1.0.0");
    assert.deepEqual(Object.values(result.groups).map(group => group.length), [1, 1, 2]);
    assert.ok(Object.values(result.groups).flat().every(installer => installer.version.channel === "stable"));
    assert.equal(result.groups.linux[0].name, "zhiji-linux-x64.AppImage");
});

test("Linux keeps the beta package format missing from the stable release", async () => {
    const result = await finalRelease(stableResponse(asset("zhiji-linux-x64.deb")));
    assert.deepEqual(result.groups.linux.map(installer => [installer.name, installer.version.channel]), [
        ["zhiji-linux-x64.deb", "stable"],
        ["zhiji_0.1.0_x86_64.AppImage", "beta"],
    ]);
    const browser = { userAgent: "X11; Linux x86_64", maxTouchPoints: 0 };
    assert.equal(await recommendedAsset(browser, "linux", result.groups.linux), result.groups.linux[0]);
});

// 正式版尚未上线、没有受支持的安装包或 API 不可达时，保留测试版。
test("website offers the public beta when the stable release cannot be loaded", async () => {
    for (const response of [new Response(null, { status: 404 }), new Response(null, { status: 503 }),
        stableResponse(), stableResponse(asset("zhiji.zip"), asset("zhiji-linux-arm64.AppImage", "https://example.com/zhiji.AppImage"))]) {
        const rendered: ReleaseResult[] = [];
        await loadDownloadRelease(release => rendered.push(release), async () => response);
        assert.equal(rendered.length, 1);
        const result = rendered[0];
        assert.ok(result?.state === "published");
        assert.equal(result.version.channel, "beta");
        assert.match(releaseOverview(result), /^公开测试版 /);
        assert.equal(result.groups.macos.length, 2);
        assert.equal(result.groups.windows.length, 1);
        assert.equal(result.groups.linux.length, 2);
        for (const asset of Object.values(result.groups).flat()) {
            assert.equal(new URL(asset.url).pathname, `/matharts/zhiji/releases/download/${asset.version.tag}/${asset.name}`);
        }
    }
});
