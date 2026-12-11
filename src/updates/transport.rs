//! 三端使用相同的有界 HTTPS 请求和 Minisign 签名验证。

use super::{DownloadActivity, DownloadSample, Offer, Outcome, PreparedPayload, UpdateError};
use crate::platform::update_install::ManualReason;
use crate::task::Cancellation;
use base64::{Engine, engine::general_purpose::STANDARD};
use cargo_packager_updater::{Config, RemoteRelease, Update};
use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;
use std::{
    io::Read,
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

const PUBLIC_KEY: &str = include_str!("../../packaging/updates/public-key.txt");
const MAX_MANIFEST: u64 = 128 * 1024;
const MAX_DOWNLOAD: u64 = 256 * 1024 * 1024;
const MIRROR: &str = "https://zhiji.0x219.com/updates";
const GITHUB: &str = "https://github.com/matharts/zhiji/releases";

/// 镜像与验证它的公钥一起传给工作线程，生产配置只取自编译时常量。
#[derive(Clone)]
pub(super) struct ReleaseFeed {
    mirror: std::borrow::Cow<'static, str>,
    public_key: std::borrow::Cow<'static, str>,
    release_api: std::borrow::Cow<'static, str>,
}

impl Default for ReleaseFeed {
    fn default() -> Self {
        Self {
            mirror: MIRROR.into(),
            public_key: PUBLIC_KEY.into(),
            release_api: "https://api.github.com/repos/matharts/zhiji/releases".into(),
        }
    }
}

#[cfg(test)]
impl ReleaseFeed {
    pub(super) fn fixture(mirror: String, public_key: String) -> Self {
        Self {
            release_api: format!("{mirror}/api").into(),
            mirror: mirror.into(),
            public_key: public_key.into(),
        }
    }
}

#[derive(Deserialize)]
struct SignedManifest {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
struct HistoryEntry {
    version: semver::Version,
    notes: String,
}

#[derive(Deserialize)]
struct Bounds {
    #[serde(default)]
    urgent: bool,
    #[serde(default)]
    prior_urgent: Option<semver::Version>,
    #[serde(default)]
    history: Vec<HistoryEntry>,
    target: String,
    size: Option<u64>,
}

/// 解码 cargo-packager 的标准签名格式，源和包都必须用编译时公钥验证。
pub(super) fn verify(bytes: &[u8], signature: &str, public_key: &str) -> Result<(), UpdateError> {
    let key = STANDARD
        .decode(public_key.trim())
        .map_err(|_| UpdateError::Signature)?;
    let signature = STANDARD
        .decode(signature.trim())
        .map_err(|_| UpdateError::Signature)?;
    let key = std::str::from_utf8(&key).map_err(|_| UpdateError::Signature)?;
    let signature = std::str::from_utf8(&signature).map_err(|_| UpdateError::Signature)?;
    PublicKey::decode(key)
        .map_err(|_| UpdateError::Signature)?
        .verify(
            bytes,
            &Signature::decode(signature).map_err(|_| UpdateError::Signature)?,
            true,
        )
        .map_err(|_| UpdateError::Signature)
}

/// 优先查询国内镜像；镜像不可用或暂未发现新版时仍可读取 GitHub。
pub(super) fn check(
    feed: &ReleaseFeed,
    destination: Result<&Path, &ManualReason>,
    cancel: &Cancellation,
) -> Result<Outcome, UpdateError> {
    let target = cargo_packager_updater::target().ok_or(UpdateError::Unavailable)?;
    let name = format!("latest-{target}.json");
    let mirror = check_source(
        &format!("{}/{name}", feed.mirror),
        &feed.public_key,
        Duration::from_secs(6),
        &target,
        destination,
        cancel,
    );
    check_with_fallback(mirror, || {
        check_source(
            &format!("{GITHUB}/latest/download/{name}"),
            &feed.public_key,
            Duration::from_secs(20),
            &target,
            destination,
            cancel,
        )
    })
}

/// 保留已验签的镜像状态，仅在备用源给出有效结果时采用它。
pub(super) fn check_with_fallback(
    mirror: Result<Outcome, UpdateError>,
    github: impl FnOnce() -> Result<Outcome, UpdateError>,
) -> Result<Outcome, UpdateError> {
    if matches!(
        mirror,
        Ok(Outcome::Checked(Some(_)) | Outcome::ManualDownload { .. })
            | Err(UpdateError::Cancelled)
    ) {
        return mirror;
    }
    let result = github();
    match (&mirror, &result) {
        (
            Ok(Outcome::Checked(None)) | Err(UpdateError::Signature | UpdateError::InvalidRelease),
            Ok(Outcome::Unpublished) | Err(UpdateError::Network),
        ) => mirror,
        _ => result,
    }
}

/// 官网静态站将缺失对象回退到 HTML 首页，按尚无镜像清单处理。
fn check_source(
    url: &str,
    public_key: &str,
    timeout: Duration,
    target: &str,
    destination: Result<&Path, &ManualReason>,
    cancel: &Cancellation,
) -> Result<Outcome, UpdateError> {
    if cancel.is_cancelled() {
        return Err(UpdateError::Cancelled);
    }
    let response = match agent(timeout, url).get(url).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(404, _)) => return Ok(Outcome::Unpublished),
        Err(_) => return Err(UpdateError::Network),
    };
    if url.starts_with(MIRROR) && response.content_type() == "text/html" {
        return Ok(Outcome::Unpublished);
    }
    let bytes = read_bounded(response.into_reader(), MAX_MANIFEST, cancel, |_, _| {})?;
    parse(
        &bytes,
        public_key,
        target,
        env!("CARGO_PKG_VERSION"),
        destination,
    )
}

/// 先验证原始载荷再解析版本及下载地址，避免未签名元数据伪造版本。
pub(super) fn parse(
    bytes: &[u8],
    key: &str,
    target: &str,
    current: &str,
    destination: Result<&Path, &ManualReason>,
) -> Result<Outcome, UpdateError> {
    let envelope: SignedManifest =
        serde_json::from_slice(bytes).map_err(|_| UpdateError::InvalidRelease)?;
    verify(envelope.payload.as_bytes(), &envelope.signature, key)?;
    let bounds: Bounds =
        serde_json::from_str(&envelope.payload).map_err(|_| UpdateError::InvalidRelease)?;
    if bounds.target != target || bounds.size.is_some_and(|n| n > MAX_DOWNLOAD) {
        return Err(UpdateError::InvalidRelease);
    }
    let release: RemoteRelease =
        serde_json::from_str(&envelope.payload).map_err(|_| UpdateError::InvalidRelease)?;
    let current = semver::Version::parse(current).map_err(|_| UpdateError::InvalidRelease)?;
    if !release.version.pre.is_empty() {
        return Err(UpdateError::InvalidRelease);
    }
    if !release.version.cmp_precedence(&current).is_gt() {
        return Ok(Outcome::Checked(None));
    }
    let url = release
        .download_url(target)
        .map_err(|_| UpdateError::InvalidRelease)?
        .clone();
    let prefix = format!("/matharts/zhiji/releases/download/v{}/", release.version);
    let filename = url.path().strip_prefix(&prefix).unwrap_or_default();
    if url.scheme() != "https"
        || url.host_str() != Some("github.com")
        || filename.is_empty()
        || !filename
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(UpdateError::InvalidRelease);
    }
    let format = release
        .format(target)
        .map_err(|_| UpdateError::InvalidRelease)?;
    if !crate::platform::update_install::supports(format) {
        return Err(UpdateError::InvalidRelease);
    }
    let signature = release
        .signature(target)
        .map_err(|_| UpdateError::InvalidRelease)?
        .clone();
    let mut history = bounds.history;
    history.retain(|entry| {
        entry.version > current && entry.version < release.version && !entry.notes.trim().is_empty()
    });
    history.sort_by(|a, b| b.version.cmp(&a.version));
    history.dedup_by(|a, b| a.version == b.version);
    let section = |version: &semver::Version, text: &str| {
        let mut lines = vec![format!("## {version}")];
        lines.extend(text.lines().map(|line| {
            line.strip_prefix("## ").map_or_else(
                || line.to_owned(),
                |heading| format!("## {version} · {heading}"),
            )
        }));
        lines.join("\n")
    };
    let notes = if history.is_empty() {
        release.notes
    } else {
        let mut sections = Vec::new();
        if let Some(text) = release.notes {
            sections.push(section(&release.version, &text));
        }
        sections.extend(
            history
                .into_iter()
                .map(|entry| section(&entry.version, &entry.notes)),
        );
        Some(sections.join("\n\n"))
    };
    let latest_urgent = (if bounds.urgent {
        Some(release.version.clone())
    } else {
        bounds.prior_urgent
    })
    .filter(|v| *v > current && *v <= release.version)
    .map(|v| [v.major, v.minor, v.patch]);
    let destination = match destination {
        Ok(path) => path,
        Err(reason) => {
            let suffix = match format {
                cargo_packager_updater::UpdateFormat::App => Some(".app.tar.gz"),
                cargo_packager_updater::UpdateFormat::Nsis => Some("-setup.exe"),
                cargo_packager_updater::UpdateFormat::AppImage => Some(".AppImage"),
                _ => None,
            };
            let download_url = suffix
                .filter(|s| filename.ends_with(s))
                .map(|_| url.to_string());
            return Ok(Outcome::ManualDownload {
                download_url,
                reason: reason.clone(),
                release: super::ReleaseDetails {
                    version: release.version.to_string(),
                    notes: notes.filter(|text| !text.trim().is_empty()),
                },
                latest_urgent,
            });
        }
    };
    Ok(Outcome::Checked(Some(Offer {
        latest_urgent,
        size: bounds.size.filter(|n| *n > 0),
        update: Update {
            config: Config {
                pubkey: key.trim().into(),
                ..Config::default()
            },
            current_version: current.to_string(),
            version: release.version.to_string(),
            body: notes,
            date: release.pub_date,
            target: target.into(),
            extract_path: destination.into(),
            download_url: url,
            signature,
            timeout: Some(Duration::from_secs(240)),
            headers: Default::default(),
            format,
        },
    })))
}

/// 镜像只提供已签名的同一资产，文件路径由已验证的 GitHub URL 派生。
pub(super) fn mirror_asset_url(feed: &ReleaseFeed, offer: &Offer) -> String {
    let filename = offer
        .update
        .download_url
        .path()
        .rsplit('/')
        .next()
        .unwrap_or_default();
    format!("{}/v{}/{filename}", feed.mirror, offer.update.version)
}

/// 下载进度只反映已读取字节；字节数与签名均通过后才能出现重启动作。
pub(super) fn download(
    feed: &ReleaseFeed,
    offer: &Offer,
    cancel: &Cancellation,
    progress: &Mutex<DownloadSample>,
) -> Result<PreparedPayload, UpdateError> {
    let mut url = mirror_asset_url(feed, offer);
    let mut bytes = Vec::new();
    let mut direct = Some(offer.update.download_url.as_str());
    let mut try_api = true;
    let mut source = "镜像";
    let mut previous_sources = Vec::new();
    let delays = [0, 2, 4, 8, 16, 30];
    for (index, delay) in delays.into_iter().enumerate() {
        if delay != 0 {
            {
                let mut sample = progress.lock().unwrap();
                if (bytes.len() as u64) < sample.received {
                    sample.record(Instant::now(), bytes.len() as u64, offer.size);
                }
                sample.activity = DownloadActivity::Reconnecting;
            }
            for _ in 0..delay * 10 {
                if cancel.is_cancelled() {
                    return Err(UpdateError::Cancelled);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        // 连接已开始时恢复下载反馈；保留同一段续传的近五秒样本。
        progress.lock().unwrap().activity = DownloadActivity::Starting;
        let error = match download_from(&url, offer, &mut bytes, cancel, progress) {
            Ok(()) => return prepare(offer, bytes, cancel, progress),
            Err(error) => error,
        };
        if cancel.is_cancelled() || matches!(error, AttemptError::Failed(UpdateError::Cancelled)) {
            return Err(UpdateError::Cancelled);
        }
        let detail = progress
            .lock()
            .unwrap()
            .failure_detail
            .clone()
            .unwrap_or_else(|| "下载失败".into());
        let remaining = delays.len() - 1 - index;
        if matches!(error, AttemptError::Failed(_)) || remaining == 0 {
            if !previous_sources.is_empty() {
                previous_sources.push(format!("{source}：{detail}"));
                progress.lock().unwrap().failure_detail = Some(previous_sources.join("；"));
            }
            return Err(UpdateError::Download);
        }
        // 过载时换源；连续断线时给剩余来源各留至少一次机会。
        let alternatives = usize::from(direct.is_some()) + usize::from(try_api);
        if matches!(error, AttemptError::Busy) || remaining <= alternatives {
            if let Some(next) = direct.take() {
                previous_sources.push(format!("{source}：{detail}"));
                url = next.to_owned();
                source = "GitHub";
            } else if try_api {
                try_api = false;
                match api_asset(feed, offer, cancel) {
                    Ok(api_url) => {
                        previous_sources.push(format!("{source}：{detail}"));
                        url = api_url;
                        source = "GitHub API";
                    }
                    Err(_) if cancel.is_cancelled() => return Err(UpdateError::Cancelled),
                    Err(api_detail) => {
                        // API 查询失败仍有原直链可重试，已收到的字节继续使用。
                        previous_sources.push(format!("{source}：{detail}"));
                        previous_sources.push(format!("GitHub API：{api_detail}"));
                    }
                }
            }
        }
    }
    Err(UpdateError::Download)
}

/// 直链持续失败时，通过同一仓库的发布 API 定位已签名清单指定的资产。
fn api_asset(feed: &ReleaseFeed, offer: &Offer, cancel: &Cancellation) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Release {
        assets: Vec<Asset>,
    }
    #[derive(Deserialize)]
    struct Asset {
        id: u64,
        name: String,
    }
    let repo = &feed.release_api;
    let url = format!("{repo}/tags/v{}", offer.update.version);
    let response = agent(Duration::from_secs(15), &url)
        .get(&url)
        .call()
        .map_err(|error| match error {
            ureq::Error::Status(code, _) => format!("HTTP {code}"),
            ureq::Error::Transport(_) => "无法连接下载服务器".into(),
        })?;
    let data = read_bounded(response.into_reader(), 512 * 1024, cancel, |_, _| {})
        .map_err(|_| "无法读取备用下载地址".to_string())?;
    let release: Release =
        serde_json::from_slice(&data).map_err(|_| "无法解析备用下载地址".to_string())?;
    let name = offer
        .update
        .download_url
        .path()
        .rsplit('/')
        .next()
        .unwrap_or_default();
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == name)
        .ok_or_else(|| "此版本没有对应的下载文件".to_string())?;
    Ok(format!("{repo}/assets/{}", asset.id))
}

enum AttemptError {
    Interrupted,
    Busy,
    Failed(UpdateError),
}

/// 镜像与 GitHub 使用同一套字节数限制和签名校验。
fn download_from(
    url: &str,
    offer: &Offer,
    bytes: &mut Vec<u8>,
    cancel: &Cancellation,
    progress: &Mutex<DownloadSample>,
) -> Result<(), AttemptError> {
    let agent = http_client(url)
        .timeout_read(Duration::from_secs(30))
        .timeout_write(Duration::from_secs(30))
        .build();
    loop {
        if cancel.is_cancelled() {
            return Err(AttemptError::Failed(UpdateError::Cancelled));
        }
        let have = bytes.len() as u64;
        // 上一次在最后一个字节后断连：只复用与签名一致的整包。
        // 若整包不符，按本次重试从零开始，不能向服务器请求文件末尾之后的范围。
        if Some(have) == offer.size {
            if verify(bytes, &offer.update.signature, &offer.update.config.pubkey).is_ok() {
                return Ok(());
            }
            bytes.clear();
            progress
                .lock()
                .unwrap()
                .record(Instant::now(), 0, offer.size);
            continue;
        }
        let mut request = agent
            .get(url)
            .set("Accept", "application/octet-stream")
            .set("Accept-Encoding", "identity");
        if have > 0 {
            request = request.set("Range", &format!("bytes={have}-"));
        }
        let response = match request.call() {
            Ok(response)
                if have > 0
                    && response.status() == 206
                    && resume_range(&response, have, offer.size).is_none() =>
            {
                None
            }
            Err(ureq::Error::Status(416, _)) if have > 0 => None,
            Ok(response) => Some(response),
            Err(ureq::Error::Status(code, _)) => {
                progress.lock().unwrap().failure_detail = Some(format!("HTTP {code}"));
                return Err(match code {
                    429 | 500 | 502 | 503 | 504 => AttemptError::Busy,
                    _ => AttemptError::Failed(UpdateError::Download),
                });
            }
            Err(ureq::Error::Transport(_)) => {
                progress.lock().unwrap().failure_detail = Some("无法连接下载服务器".into());
                return Err(AttemptError::Interrupted);
            }
        };
        if let Some(response) = response {
            return receive_download(response, offer.size, bytes, cancel, progress).map_err(
                |err| match err {
                    UpdateError::Network => AttemptError::Interrupted,
                    err => AttemptError::Failed(err),
                },
            );
        }
        // 来源不接受已有的片段时，立即不带 Range 重取一次，重新计算速度。
        bytes.clear();
        progress
            .lock()
            .unwrap()
            .record(Instant::now(), 0, offer.size);
    }
}

pub(super) fn receive_download(
    response: ureq::Response,
    signed_size: Option<u64>,
    bytes: &mut Vec<u8>,
    cancel: &Cancellation,
    progress: &Mutex<DownloadSample>,
) -> Result<(), UpdateError> {
    let have = bytes.len() as u64;
    let partial = response.status() == 206;
    let (expected, body_end) = match response.status() {
        200 => {
            bytes.clear();
            let length = response_length(&response);
            (length.or(signed_size), length)
        }
        206 if have > 0 => {
            let Some(range) = resume_range(&response, have, signed_size) else {
                progress.lock().unwrap().failure_detail = Some("服务器返回的续传范围无效".into());
                bytes.clear();
                return Err(UpdateError::Download);
            };
            (range.total, Some(range.end + 1))
        }
        _ => {
            progress.lock().unwrap().failure_detail = Some("下载服务器返回了意外的响应".into());
            bytes.clear();
            return Err(UpdateError::Download);
        }
    };
    if expected.is_some_and(|n| n > MAX_DOWNLOAD) {
        progress.lock().unwrap().failure_detail = Some("更新包超过下载上限".into());
        return Err(UpdateError::Download);
    }
    progress
        .lock()
        .unwrap()
        .record(Instant::now(), bytes.len() as u64, expected);
    append_bounded(
        response.into_reader(),
        bytes,
        body_end
            .unwrap_or(MAX_DOWNLOAD)
            .min(signed_size.unwrap_or(MAX_DOWNLOAD)),
        cancel,
        |received, _| {
            progress
                .lock()
                .unwrap()
                .record(Instant::now(), received, expected);
        },
    )
    .inspect_err(|e| match e {
        UpdateError::Network => {
            progress.lock().unwrap().failure_detail = Some("下载连接中断".into())
        }
        UpdateError::Download => {
            progress.lock().unwrap().failure_detail = Some("更新包超过允许的长度".into())
        }
        _ => {}
    })?;
    let received = bytes.len() as u64;
    if body_end.is_some_and(|n| n != received) || partial && expected.is_some_and(|n| received < n)
    {
        progress.lock().unwrap().failure_detail = Some("下载内容不完整".into());
        return Err(UpdateError::Network);
    }
    // 完整收到 HTTP 响应但包与签名清单不符时应原位提示，而非按断线自动续传。
    if bytes.is_empty() || signed_size.is_some_and(|n| n != received) {
        let mut sample = progress.lock().unwrap();
        sample.activity = DownloadActivity::CheckingSize;
        sample.failure_detail = Some("下载内容不完整或与签名清单的长度不符".into());
        return Err(UpdateError::Download);
    }
    Ok(())
}

pub(super) struct ResumeRange {
    end: u64,
    pub(super) total: Option<u64>,
}

fn response_length(response: &ureq::Response) -> Option<u64> {
    response
        .header("Content-Length")?
        .parse()
        .ok()
        .filter(|n| *n > 0)
}

fn resume_range(
    response: &ureq::Response,
    offset: u64,
    signed_size: Option<u64>,
) -> Option<ResumeRange> {
    parse_range(
        response.header("Content-Range"),
        offset,
        signed_size,
        response_length(response),
    )
}

// Content-Range 允许 * 表示未知总量。即使没有总量，也要核准起点、终点和报文长度。
pub(super) fn parse_range(
    header: Option<&str>,
    offset: u64,
    signed: Option<u64>,
    length: Option<u64>,
) -> Option<ResumeRange> {
    let (range, total) = header?.strip_prefix("bytes ")?.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let end: u64 = end.parse().ok()?;
    if start.parse() != Ok(offset)
        || end < offset
        || end >= MAX_DOWNLOAD
        || length.is_some_and(|n| n != end - offset + 1)
    {
        return None;
    }
    let total = if total == "*" {
        signed.or(length.map(|_| end + 1))
    } else {
        let declared = total.parse::<u64>().ok()?;
        if signed.is_some_and(|n| n != declared) {
            return None;
        }
        Some(declared)
    };
    if total.is_some_and(|n| n <= end || n > MAX_DOWNLOAD) {
        return None;
    }
    Some(ResumeRange { end, total })
}

fn prepare(
    offer: &Offer,
    bytes: Vec<u8>,
    cancel: &Cancellation,
    progress: &Mutex<DownloadSample>,
) -> Result<PreparedPayload, UpdateError> {
    if cancel.is_cancelled() {
        return Err(UpdateError::Cancelled);
    }
    progress.lock().unwrap().activity = DownloadActivity::CheckingSize;
    if bytes.is_empty() || offer.size.is_some_and(|n| n != bytes.len() as u64) {
        progress.lock().unwrap().failure_detail = Some("下载内容不完整".into());
        return Err(UpdateError::Download);
    }
    #[cfg(not(target_os = "macos"))]
    {
        progress.lock().unwrap().activity = DownloadActivity::Verifying;
    }
    verify(&bytes, &offer.update.signature, &offer.update.config.pubkey)?;
    #[cfg(target_os = "macos")]
    {
        progress.lock().unwrap().activity = DownloadActivity::Unpacking;
        let directory = crate::platform::update_install::stage_mac_archive(
            &bytes,
            &offer.update.version,
            &offer.update.extract_path,
        )?;
        if cancel.is_cancelled() {
            return Err(UpdateError::Cancelled);
        }
        progress.lock().unwrap().activity = DownloadActivity::Verifying;
        crate::platform::update_install::verify_mac_signer(
            &directory.path().join("知几.app"),
            &offer.update.extract_path,
        )?;
        Ok(PreparedPayload::Bundle(directory))
    }
    #[cfg(not(target_os = "macos"))]
    Ok(PreparedPayload::Bytes(bytes))
}

/// 网络读取的资源上限及取消在每块数据之后检查，不盲信 Content-Length。
pub(super) fn read_bounded(
    reader: impl Read,
    limit: u64,
    cancel: &Cancellation,
    progress: impl FnMut(u64, u64),
) -> Result<Vec<u8>, UpdateError> {
    let mut bytes = Vec::new();
    append_bounded(reader, &mut bytes, limit, cancel, progress)?;
    Ok(bytes)
}

fn append_bounded(
    mut reader: impl Read,
    bytes: &mut Vec<u8>,
    limit: u64,
    cancel: &Cancellation,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), UpdateError> {
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        if cancel.is_cancelled() {
            return Err(UpdateError::Cancelled);
        }
        let count = reader.read(&mut buffer).map_err(|_| UpdateError::Network)?;
        if count == 0 {
            return Ok(());
        }
        if bytes.len() as u64 + count as u64 > limit {
            bytes.clear();
            return Err(UpdateError::Download);
        }
        bytes.extend_from_slice(&buffer[..count]);
        progress(bytes.len() as u64, limit);
    }
}

/// GitHub 下载会重定向到资产域名；禁止从 HTTPS 降级且设置连接、读取和总体超时。
fn agent(timeout: Duration, url: &str) -> ureq::Agent {
    http_client(url).timeout(timeout).build()
}

fn http_client(_url: &str) -> ureq::AgentBuilder {
    let builder = ureq::AgentBuilder::new().https_only(true);
    #[cfg(test)]
    let builder = if _url.starts_with("http://127.0.0.1:") {
        builder.https_only(false)
    } else {
        builder
    };
    builder
        .redirects(5)
        .timeout_connect(Duration::from_secs(5))
        .user_agent(concat!("Zhiji/", env!("CARGO_PKG_VERSION")))
}
