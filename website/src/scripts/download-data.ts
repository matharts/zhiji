const downloadRoot =
    "https://github.com/matharts/zhiji/releases/download/";

export type Platform = "macos" | "windows" | "linux";
export interface DownloadAsset { name: string; url: string; }
export type AssetGroups<Asset extends DownloadAsset = DownloadAsset> = Record<Platform, Asset[]>;

type Architecture = "arm64" | "x64";
type BrowserDevice = Pick<Navigator, "userAgent" | "maxTouchPoints"> & {
    userAgentData?: {
        platform: string;
        mobile: boolean;
        getHighEntropyValues(hints: string[]): Promise<{ architecture?: string; bitness?: string }>;
    };
};

/** 识别受支持的桌面系统，排除用 Mac 标识请求桌面网页的 iPad。 */
export function desktopPlatform(browser: BrowserDevice): Platform | undefined {
    const hints = browser.userAgentData;
    const agent = browser.userAgent;
    if (hints?.mobile || /Android|iPhone|iPad|iPod|Windows Phone|CrOS/i.test(agent)) return;
    const platform = hints?.platform || agent;
    if (/Windows/i.test(platform)) return "windows";
    if (/Mac/i.test(platform) && !browser.maxTouchPoints) return "macos";
    if (/Linux/i.test(platform)) return "linux";
}

/** 从包名或旧版桌面 UA 中读取明确的 64 位架构标识。 */
export function architectureIn(value: string): Architecture | undefined {
    if (/(?:^|[^a-z0-9])(?:arm64|aarch64)(?=$|[^a-z0-9])/i.test(value)) return "arm64";
    if (/(?:^|[^a-z0-9])(?:x64|x86_64|amd64)(?=$|[^a-z0-9])/i.test(value)) return "x64";
}

function isUniversalMacPackage(name: string): boolean {
    return /(?:^|[-_.])universal2?(?=[-_.]|$)/i.test(name);
}

/** 同架构的 Linux 安装格式各自替换，以保留便携版和系统包的安装选择。 */
function installerTargets(platform: Platform, name: string): string[] {
    const architecture = architectureIn(name);
    const architectures = platform === "macos" && isUniversalMacPackage(name)
        ? ["arm64", "x64"]
        : architecture ? [architecture] : [];
    if (platform !== "linux") return architectures;
    const format = /\.(appimage|deb|rpm)$/i.exec(name)?.[1].toLowerCase() ?? "archive";
    return architectures.map(target => `${target}/${format}`);
}

/** 只有明确覆盖同一安装目标的正式版才替换测试版。 */
export function installersWithFallback<Asset extends DownloadAsset>(
    platform: Platform,
    stable: Asset[],
    beta: Asset[],
): Asset[] {
    const covered = new Set(stable.flatMap(asset => installerTargets(platform, asset.name)));
    return stable.concat(beta.filter(asset => {
        const targets = installerTargets(platform, asset.name);
        return targets.length === 0 || targets.some(target => !covered.has(target));
    }));
}

/** Mac 安装包以芯片类型命名按钮，其他平台显示文件名。 */
export function downloadLabel(platform: Platform, name: string): string {
    const architecture = platform === "macos" ? architectureIn(name) : undefined;
    if (architecture === "arm64") return "下载 Apple 芯片版";
    if (architecture === "x64") return "下载 Intel 芯片版";
    return `下载 ${name}`;
}

/** 只推荐确定匹配的包；Apple 芯片上的旧版 UA 也可能含 Intel 字样。 */
export async function recommendedAsset<Asset extends DownloadAsset>(
    browser: BrowserDevice,
    platform: Platform,
    assets: Asset[],
): Promise<Asset | undefined> {
    const hints = await browser.userAgentData?.getHighEntropyValues?.(["architecture", "bitness"]).catch(() => undefined);
    if (hints?.bitness && hints.bitness !== "64") return;
    let architecture: Architecture | undefined;
    if (hints?.architecture) {
        if (hints.bitness === "64" && hints.architecture === "arm") architecture = "arm64";
        if (hints.bitness === "64" && hints.architecture === "x86") architecture = "x64";
    } else if (platform !== "macos") {
        architecture = architectureIn(browser.userAgent);
    }
    const match = architecture && assets.find(asset => architectureIn(asset.name) === architecture);
    return match
        ?? (platform === "macos" ? assets.find(asset => isUniversalMacPackage(asset.name)) : undefined);
}

/** 校验页面数据属性是否为支持的平台，避免用任意键索引资源组。 */
export function isPlatform(value: string | undefined): value is Platform {
    return value === "macos" || value === "windows" || value === "linux";
}

/** 按安装包扩展名和归档文件的平台标识分类，无法识别时忽略。 */
function platformFor(name: string): Platform | null {
    const file = name.toLowerCase();
    // .app.tar.gz 是应用内更新器消费的归档；官网手动安装提供各架构的 ZIP。
    if (file.endsWith(".app.tar.gz")) return null;
    if (/\.(dmg|pkg)$/.test(file)) return "macos";
    if (/\.(exe|msi)$/.test(file)) return "windows";
    if (/\.(deb|rpm|appimage)$/.test(file)) return "linux";
    if (!/\.(zip|tar\.gz|tgz)$/.test(file)) return null;
    if (/(^|[-_.])(macos|darwin|osx|mac)([-_.]|$)/.test(file)) return "macos";
    if (/(^|[-_.])(windows|win32|win64|win)([-_.]|$)/.test(file))
        return "windows";
    if (/(^|[-_.])(linux)([-_.]|$)/.test(file)) return "linux";
    return null;
}

/** 校验不可信发布数据，只接收本仓库发布下载目录中的可识别安装包。 */
export function groupReleaseAssets(release: unknown): AssetGroups {
    const groups: AssetGroups = { macos: [], windows: [], linux: [] };
    if (typeof release !== "object" || release === null || !("assets" in release) || !Array.isArray(release.assets)) return groups;
    const assets: unknown[] = release.assets;
    for (const asset of assets) {
        if (
            typeof asset !== "object" || asset === null ||
            !("name" in asset) || !("browser_download_url" in asset) ||
            typeof asset.name !== "string" ||
            typeof asset.browser_download_url !== "string"
        )
            continue;
        const platform = platformFor(asset.name);
        let url: URL;
        try {
            url = new URL(asset.browser_download_url);
        } catch {
            continue;
        }
        if (!platform || !url.href.startsWith(downloadRoot)) continue;
        groups[platform].push({ name: asset.name, url: url.href });
    }
    groups.linux.sort((left, right) =>
        Number(right.name.toLowerCase().endsWith(".appimage")) -
        Number(left.name.toLowerCase().endsWith(".appimage")),
    );
    return groups;
}
