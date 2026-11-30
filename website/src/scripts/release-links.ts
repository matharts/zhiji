import { desktopPlatform, isPlatform, recommendedAsset, type AssetGroups } from "./download-data.ts";
import { fetchDownloadRelease, releaseLabel, type ReleaseResult } from "./release.ts";

const platformNames = { macos: "Mac", windows: "Windows", linux: "Linux" };

/** 为主下载入口匹配当前桌面，架构未知或缺包时保留手动选择。 */
async function updateRecommendedDownloads(groups: AssetGroups): Promise<void> {
    const links = document.querySelectorAll<HTMLAnchorElement>("[data-recommended-download]");
    const platform = desktopPlatform(navigator);
    if (!links.length || !platform || !groups[platform].length) return;
    const name = platformNames[platform];
    links.forEach(link => {
        link.href = `/download/#platform-${platform}`;
        const label = link.querySelector("[data-download-label]");
        if (label) label.textContent = `选择 ${name} 版本`;
    });
    const asset = await recommendedAsset(navigator, platform, groups[platform]);
    if (!asset) return;
    links.forEach(link => {
        link.href = asset.url;
        const label = link.querySelector("[data-download-label]");
        if (label) label.textContent = `下载 ${name} 版`;
    });
    document.querySelectorAll<HTMLElement>("[data-download-alternatives]").forEach(link => { link.hidden = false; });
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
    const beta = document.querySelector<HTMLElement>("[data-release-beta]");
    if (beta && release.state === "published" && release.channel === "beta") {
        beta.textContent = releaseLabel(release);
        beta.hidden = false;
    } else if (beta) {
        beta.hidden = true;
    }

    const summary = document.querySelector("[data-release-summary]");
    if (!summary) return;
    switch (release.state) {
        case "unpublished": summary.textContent = "正式版尚未发布"; break;
        case "unavailable": summary.textContent = "暂时无法获取版本信息"; break;
        case "published":
            summary.textContent = hasDownloads
                ? releaseLabel(release)
                : `正式版 ${release.tag} 暂无可用安装包`;
            break;
    }
}

/** 下载页由安装包面板负责查询，其余页面共用一次发布查询。 */
export async function loadReleaseLinks(): Promise<void> {
    if (document.querySelector("[data-release-status]")) return;
    const release = await fetchDownloadRelease();
    updateReleaseLinks(release);
    if (release.state === "published") await updateRecommendedDownloads(release.groups);
}
