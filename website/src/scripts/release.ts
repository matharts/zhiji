import { groupReleaseAssets, installersWithFallback } from "./download-data.ts";
import type { AssetGroups, DownloadAsset, Platform } from "./download-data.ts";

const endpoint = "https://api.github.com/repos/matharts/zhiji/releases/latest";
// 随官网部署已公开测试版的下载链接；清空文件列表即可撤下入口。
const betaTag = "0.1.0-beta.1";
const betaAssets = [
    "zhiji-0.1.0-macos-arm64.zip",
    "zhiji-0.1.0-macos-x86_64.zip",
    "zhiji_0.1.0_x64-setup.exe",
    "zhiji_0.1.0_x86_64.AppImage",
    "zhiji_0.1.0_amd64.deb",
];

type ReleaseVersion = { channel: "stable" | "beta"; tag: string };
type PublishedAsset = DownloadAsset & { version: ReleaseVersion };
type PublishedRelease = { state: "published"; version: ReleaseVersion; groups: AssetGroups<PublishedAsset> };

export type ReleaseResult =
    | { state: "unpublished" }
    | { state: "unavailable" }
    | PublishedRelease;

function groupByPlatform(assetsFor: (platform: Platform) => PublishedAsset[]): PublishedRelease["groups"] {
    return { macos: assetsFor("macos"), windows: assetsFor("windows"), linux: assetsFor("linux") };
}

function publishedRelease(version: ReleaseVersion, source: unknown): PublishedRelease {
    const assets = groupReleaseAssets(source);
    return {
        state: "published",
        version,
        groups: groupByPlatform(platform => assets[platform].map(asset => ({ ...asset, version }))),
    };
}

// Astro 构建与浏览器共用同一份公开测试版数据。
export const publicBetaRelease: PublishedRelease | undefined = betaAssets.length
    ? publishedRelease({ channel: "beta", tag: betaTag }, { assets: betaAssets.map(name => ({
        name,
        browser_download_url: `https://github.com/matharts/zhiji/releases/download/${betaTag}/${name}`,
    })) })
    : undefined;

/** 查询最新正式发布，区分未发布和暂不可用；八秒超时后返回可降级状态。 */
export async function fetchLatestRelease(fetcher: typeof fetch = fetch): Promise<ReleaseResult> {
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), 8000);
    try {
        const response = await fetcher(endpoint, {
            headers: { Accept: "application/vnd.github+json" },
            signal: controller.signal,
        });
        if (response.status === 404) return { state: "unpublished" };
        if (!response.ok) return { state: "unavailable" };
        const release: unknown = await response.json();
        if (typeof release !== "object" || release === null || !("tag_name" in release) ||
            typeof release.tag_name !== "string" || !release.tag_name) return { state: "unavailable" };
        return publishedRelease({ channel: "stable", tag: release.tag_name }, release);
    } catch {
        return { state: "unavailable" };
    } finally {
        clearTimeout(timeout);
    }
}

/** 立即展示公开测试版，后台查到正式版后按安装目标替换。 */
export async function loadDownloadRelease(render: (release: ReleaseResult) => void, fetcher: typeof fetch = fetch): Promise<void> {
    const beta = publicBetaRelease;
    if (beta) render(beta);
    const stable = await fetchLatestRelease(fetcher);
    if (!beta) {
        render(stable);
    } else if (stable.state === "published" && Object.values(stable.groups).some(assets => assets.length)) {
        const groups = groupByPlatform(platform =>
            installersWithFallback(platform, stable.groups[platform], beta.groups[platform]));
        render({ ...stable, groups });
    }
}

/** 首页与下载页使用相同的发布渠道文案。 */
export function releaseLabel(release: ReleaseVersion): string {
    return release.channel === "beta" ? `公开测试版 ${release.tag}` : `最新正式版 ${release.tag}`;
}

// 仅列入已确认使用临时签名的发布，后续版本按各自的签名情况更新。
const adHocMacTags = new Set(["0.1.0-beta.1", "v0.1.1"]);

export function macNeedsFirstOpenGuide(version: ReleaseVersion): boolean {
    return adHocMacTags.has(version.tag);
}

/** 部分架构可能回退到测试版，提示中只列出实际使用临时签名的版本。 */
export function adHocMacVersions(assets: PublishedAsset[]): string {
    return [...new Set(assets.filter(asset => macNeedsFirstOpenGuide(asset.version))
        .map(asset => asset.version.tag))].join("、");
}

export function hasBetaFallback(release: PublishedRelease): boolean {
    return release.version.channel === "stable" && Object.values(release.groups).some(
        assets => assets.some(asset => asset.version.channel === "beta"),
    );
}

export function releaseOverview(release: PublishedRelease): string {
    return hasBetaFallback(release) ? "提供正式版与公开测试版" : releaseLabel(release.version);
}
