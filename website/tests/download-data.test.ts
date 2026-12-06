import test from "node:test";
import assert from "node:assert/strict";
import { desktopPlatform, groupReleaseAssets, recommendedAsset } from "../src/scripts/download-data.ts";

const root =
    "https://github.com/matharts/zhiji/releases/download/v1.0.0/";
// 构造发布资产元数据，允许覆盖地址以验证外部或非法下载链接。
const asset = (name: string, url = root + name) => ({
    name,
    browser_download_url: url,
});

// 仅认可本仓库的桌面安装包，排除校验文件、外部仓库和危险地址协议。
test("only trusted, recognizable desktop packages become download links", () => {
    const groups = groupReleaseAssets({
        assets: [
            asset("ziwei-macos-arm64.dmg"),
            asset("ziwei-windows-x64.exe"),
            asset("ziwei-linux-x64.tar.gz"),
            asset("ziwei-macos-x64.zip"),
            asset("zhiji-0.1.1-macos-aarch64.app.tar.gz"),
            asset("zhiji-0.1.1-macos-x86_64.app.tar.gz"),
            asset("ziwei.zip"),
            asset("ziwei-windows-x64.exe.sha256"),
            asset("fake.exe", "https://example.com/fake.exe"),
            asset(
                "other.exe",
                "https://github.com/other/repo/releases/download/v1/other.exe",
            ),
            asset("bad.exe", "javascript:alert(1)"),
        ],
    });
    assert.deepEqual(
        groups.macos.map((item) => item.name),
        ["ziwei-macos-arm64.dmg", "ziwei-macos-x64.zip"],
    );
    assert.deepEqual(
        groups.windows.map((item) => item.name),
        ["ziwei-windows-x64.exe"],
    );
    assert.deepEqual(
        groups.linux.map((item) => item.name),
        ["ziwei-linux-x64.tar.gz"],
    );
});

// 发布数据缺失时返回各平台空列表，供界面呈现无可用下载状态。
test("missing release assets produce empty platform lists", () => {
    assert.deepEqual(groupReleaseAssets(null), {
        macos: [],
        windows: [],
        linux: [],
    });
    assert.deepEqual(groupReleaseAssets({ assets: null }), {
        macos: [],
        windows: [],
        linux: [],
    });
});

// Linux 优先提供支持应用内更新的 AppImage，同时保留系统包渠道。
test("Linux offers AppImage before system packages", () => {
    const groups = groupReleaseAssets({
        assets: [asset("zhiji.deb"), asset("zhiji-linux.tar.gz"), asset("zhiji.AppImage")],
    });
    assert.deepEqual(groups.linux.map(item => item.name),
        ["zhiji.AppImage", "zhiji.deb", "zhiji-linux.tar.gz"]);
});

// iPad 的桌面模式可能使用 Mac UA，Android 和 ChromeOS 也不应匹配桌面安装包。
test("only desktop operating systems get a recommended download", () => {
    assert.equal(desktopPlatform({ userAgent: "Macintosh; Intel Mac OS X", maxTouchPoints: 0 }), "macos");
    assert.equal(desktopPlatform({ userAgent: "Macintosh; Intel Mac OS X", maxTouchPoints: 5 }), undefined);
    assert.equal(desktopPlatform({ userAgent: "Linux; Android 14", maxTouchPoints: 5 }), undefined);
    assert.equal(desktopPlatform({ userAgent: "X11; CrOS x86_64", maxTouchPoints: 0 }), undefined);
    assert.equal(desktopPlatform({ userAgent: "Windows NT 10.0; Win64; x64", maxTouchPoints: 5 }), "windows");
    assert.equal(desktopPlatform({ userAgent: "X11; Linux x86_64", maxTouchPoints: 0 }), "linux");
});

// Mac 只优先使用明确的芯片提示，架构未知时仅可直接推荐通用包。
test("Mac downloads respect architecture hints and never guess Intel from Safari's UA", async () => {
    const browser = { userAgent: "Macintosh; Intel Mac OS X", maxTouchPoints: 0 };
    const groups = groupReleaseAssets({ assets: [asset("zhiji-macos-arm64.zip"), asset("zhiji-macos-x86_64.zip")] });
    assert.equal(await recommendedAsset(browser, "macos", groups.macos), undefined);
    for (const [architecture, index] of [["arm", 0], ["x86", 1]] as const) {
        const userAgentData = { platform: "macOS", mobile: false, getHighEntropyValues: async () => ({ architecture, bitness: "64" }) };
        assert.equal(await recommendedAsset({ ...browser, userAgentData }, "macos", groups.macos), groups.macos[index]);
    }
    const universal = groupReleaseAssets({ assets: [asset("zhiji-macos-universal.dmg")] }).macos;
    assert.equal(await recommendedAsset(browser, "macos", universal), universal[0]);
});

// Windows ARM 的芯片提示优先于兼容性 UA，Linux 同架构时优先选 AppImage。
test("Windows and Linux links use compatible assets and favor AppImage", async () => {
    const browser = { userAgent: "Windows NT 10.0; Win64; x64", maxTouchPoints: 0 };
    const groups = groupReleaseAssets({ assets: [
        asset("zhiji_0.1.0_x64-setup.exe"), asset("zhiji_0.1.0_amd64.deb"), asset("zhiji_0.1.0_x86_64.AppImage"),
    ] });
    assert.equal(await recommendedAsset(browser, "windows", groups.windows), groups.windows[0]);
    const userAgentData = { platform: "Windows", mobile: false, getHighEntropyValues: async () => ({ architecture: "arm", bitness: "64" }) };
    assert.equal(await recommendedAsset({ ...browser, userAgentData }, "windows", groups.windows), undefined);
    assert.equal(await recommendedAsset({ ...browser, userAgent: "X11; Linux x86_64" }, "linux", groups.linux), groups.linux[0]);
    assert.equal(await recommendedAsset({ ...browser, userAgent: "X11; Linux aarch64" }, "linux", groups.linux), undefined);
});
