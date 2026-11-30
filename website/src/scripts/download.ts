import { loadDownloadRelease, publicBetaRelease, releaseLabel, type ReleaseResult } from "./release.ts";
import { updateReleaseLinks } from "./release-links.ts";
import { desktopPlatform, downloadLabel, isPlatform, type Platform } from "./download-data.ts";

const status = document.querySelector<HTMLElement>("[data-release-status]");
const title = document.querySelector<HTMLElement>("[data-install-title]");
const options = document.querySelector<HTMLElement>("[data-install-options]");
const fallback = document.querySelector<HTMLElement>("[data-download-fallback]");
const containers = document.querySelectorAll<HTMLElement>("[data-platform]");
const buttons = document.querySelectorAll<HTMLButtonElement>("[data-select-platform]");
const retry = document.querySelector<HTMLButtonElement>("[data-release-retry]");
const detected = desktopPlatform(navigator);
let available: Platform[] = [];

/** 优先打开可用的深链接平台，其次打开当前系统，无法匹配时列出全部。 */
function selectFromLocation(): void {
    const linked = window.location.hash.replace(/^#platform-/, "");
    const preferred = isPlatform(linked) && available.includes(linked) ? linked : detected;
    selectPlatform(preferred && available.includes(preferred) ? preferred : undefined, false);
}

/** 平台选择只切换面板，由用户决定是否下载文件。 */
function selectPlatform(platform: Platform | undefined, animate: boolean): void {
    buttons.forEach(button => button.setAttribute("aria-pressed", String(button.dataset.selectPlatform === platform)));
    containers.forEach(container => {
        const target = container.dataset.platform;
        container.hidden = !isPlatform(target) || !available.includes(target) || (platform !== undefined && target !== platform);
        // 只为用户切换的可见面板播放一次短过渡。
        container.getAnimations().forEach(animation => animation.cancel());
        if (!container.hidden && animate && !window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
            container.animate(
                [{ opacity: 0.65, transform: "translateY(6px)" }, { opacity: 1, transform: "translateY(0)" }],
                { duration: 240, easing: "cubic-bezier(.16,1,.3,1)" },
            );
        }
    });
}

/** 初始化已预渲染的公测面板，或将当前面板切换到正式版。 */
function renderRelease(status: HTMLElement, release: ReleaseResult): void {
    updateReleaseLinks(release);
    if (release.state === "unpublished") {
        status.textContent = "知几正式版尚未发布。";
        return;
    }
    if (release.state === "unavailable") {
        status.textContent = "暂时无法获取版本信息。";
        if (retry) { retry.hidden = false; retry.disabled = false; }
        return;
    }

    available = [];
    buttons.forEach(button => {
        const platform = button.dataset.selectPlatform;
        button.hidden = !isPlatform(platform) || release.groups[platform].length === 0;
        if (!button.hidden && isPlatform(platform)) available.push(platform);
    });
    if (!available.length) {
        status.textContent = `正式版 ${release.tag} 暂无可用安装包。`;
        return;
    }

    containers.forEach(container => {
        const target = container.querySelector<HTMLElement>("[data-assets]");
        const platform = container.dataset.platform;
        // 测试版文件已随静态页面生成，保留原有链接和焦点。
        if (release.channel === "beta" || !target || !isPlatform(platform) || !available.includes(platform)) return;
        const list = document.createElement("ul");
        list.className = "download-list";
        release.groups[platform].forEach(asset => {
            const item = document.createElement("li");
            const link = document.createElement("a");
            link.href = asset.url;
            link.textContent = downloadLabel(platform, asset.name);
            if (platform === "macos") link.title = asset.name;
            item.append(link);
            list.append(item);
        });
        target.replaceChildren(list);
    });
    const macosBetaNote = document.querySelector<HTMLElement>("[data-macos-beta-note]");
    if (macosBetaNote) macosBetaNote.hidden = release.channel !== "beta";
    if (title) title.textContent = "选择桌面系统";
    status.textContent = releaseLabel(release);
    selectFromLocation();
    if (options) options.hidden = false;
    if (fallback) fallback.hidden = true;
}

/** 有公开测试版时保留可操作的内容，等待后台查询。 */
async function loadRelease(status: HTMLElement): Promise<void> {
    if (retry) { retry.hidden = true; retry.disabled = true; }
    if (!publicBetaRelease) status.textContent = "正在查询最新版本…";
    await loadDownloadRelease(release => renderRelease(status, release));
}

buttons.forEach(button => button.addEventListener("click", () => {
    const platform = button.dataset.selectPlatform;
    if (!isPlatform(platform) || !available.includes(platform)) return;
    selectPlatform(platform, true);
    history.replaceState(null, "", `#platform-${platform}`);
}));
window.addEventListener("hashchange", selectFromLocation);

if (status) void loadRelease(status);
retry?.addEventListener("click", () => { if (status && !retry.disabled) void loadRelease(status); });
