import { groupReleaseAssets } from "./download-data.ts";
import type { AssetGroups } from "./download-data.ts";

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

export type PublishedRelease = { state: "published"; channel: "stable" | "beta"; tag: string; groups: AssetGroups };

export type ReleaseResult =
    | { state: "unpublished" }
    | { state: "unavailable" }
    | PublishedRelease;

// Astro 构建与浏览器共用同一份公开测试版数据。
export const publicBetaRelease: PublishedRelease | undefined = betaAssets.length ? {
    state: "published",
    channel: "beta",
    tag: betaTag,
    groups: groupReleaseAssets({ assets: betaAssets.map(name => ({
        name,
        browser_download_url: `https://github.com/matharts/zhiji/releases/download/${betaTag}/${name}`,
    })) }),
} : undefined;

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
        return {
            state: "published",
            channel: "stable",
            tag: release.tag_name,
            groups: groupReleaseAssets(release),
        };
    } catch {
        return { state: "unavailable" };
    } finally {
        clearTimeout(timeout);
    }
}

/** 立即展示公开测试版，后台查到有安装包的正式版后再更新入口。 */
export async function loadDownloadRelease(render: (release: ReleaseResult) => void, fetcher: typeof fetch = fetch): Promise<void> {
    if (publicBetaRelease) render(publicBetaRelease);
    const stable = await fetchLatestRelease(fetcher);
    if (!publicBetaRelease || (stable.state === "published" && Object.values(stable.groups).some(assets => assets.length))) {
        render(stable);
    }
}

/** 首页与下载页使用相同的发布渠道文案。 */
export function releaseLabel(release: PublishedRelease): string {
    return release.channel === "beta" ? `公开测试版 ${release.tag}` : `最新正式版 ${release.tag}`;
}
