import { desktopPlatform, isPlatform, recommendedAsset } from "./download-data.ts";
import { loadDownloadRelease, macNeedsFirstOpenGuide, releaseLabel, releaseOverview, type ReleaseResult } from "./release.ts";

const platformNames = { macos: "Mac", windows: "Windows", linux: "Linux" };
let recommendationRevision = 0;

/** 为主下载入口匹配当前桌面，架构未知或缺包时保留手动选择。 */
async function updateRecommendedDownloads(release: ReleaseResult): Promise<void> {
    const revision = ++recommendationRevision;
    const links = document.querySelectorAll<HTMLAnchorElement>("[data-recommended-download]");
    if (!links.length) return;
    const alternatives = document.querySelector<HTMLElement>("[data-download-alternatives]");
    const guide = document.querySelector<HTMLElement>("[data-macos-first-open]");
    if (alternatives) alternatives.hidden = true;
    if (guide) guide.hidden = true;
    const device = desktopPlatform(navigator);
    const platform = release.state === "published" && device && release.groups[device].length ? device : undefined;
    links.forEach(link => {
        link.href = platform ? `/download/#platform-${platform}` : "/download/";
        const label = link.querySelector("[data-download-label]");
        if (label) label.textContent = platform ? `选择 ${platformNames[platform]} 版本` : "查看下载";
    });
    if (release.state !== "published" || !platform) return;
    const asset = await recommendedAsset(navigator, platform, release.groups[platform]);
    // 正式版可能在架构查询结束前到达，过期的测试版结果不得覆盖它。
    if (!asset || revision !== recommendationRevision) return;
    links.forEach(link => {
        link.href = asset.url;
        const label = link.querySelector("[data-download-label]");
        if (label) label.textContent = `下载 ${platformNames[platform]} 版`;
    });
    document.querySelectorAll("[data-release-version], [data-release-summary]").forEach(status => {
        status.textContent = releaseLabel(asset.version);
    });
    if (alternatives) alternatives.hidden = false;
    if (guide) guide.hidden = platform !== "macos" || !macNeedsFirstOpenGuide(asset.version);
}

/** 根据查询结果显示发布状态及实际可用的下载入口。 */
export function updateReleaseLinks(release: ReleaseResult): void {
    const groups = release.state === "published" ? release.groups : null;
    const hasDownloads = groups !== null && Object.values(groups).some(assets => assets.length > 0);
    document.querySelectorAll<HTMLElement>("[data-download]").forEach(element => {
        const platform = element.dataset.download;
        element.hidden = isPlatform(platform) ? !groups?.[platform].length : !hasDownloads;
    });
    const unpublished = document.querySelector<HTMLElement>("[data-release-unpublished]");
    if (unpublished) unpublished.hidden = release.state !== "unpublished";
    const version = document.querySelector<HTMLElement>("[data-release-version]");
    if (version) {
        version.hidden = !hasDownloads;
        if (release.state === "published" && hasDownloads) version.textContent = releaseOverview(release);
    }

    const summary = document.querySelector("[data-release-summary]");
    if (!summary) return;
    switch (release.state) {
        case "unpublished": summary.textContent = "正式版尚未发布"; break;
        case "unavailable": summary.textContent = "暂时无法获取版本信息"; break;
        case "published":
            summary.textContent = hasDownloads
                ? releaseOverview(release)
                : `正式版 ${release.version.tag} 暂无可用安装包`;
            break;
    }
}

/** 下载页由安装包面板负责查询，其余页面共用一次发布查询。 */
export async function loadReleaseLinks(): Promise<void> {
    if (document.querySelector("[data-release-status]")) return;
    await loadDownloadRelease(release => {
        updateReleaseLinks(release);
        void updateRecommendedDownloads(release);
    });
}
