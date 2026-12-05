use super::{Image, compare};
use std::io;
use std::path::{Path, PathBuf};

/// 比较固定参考图，只在比较失败时将证据保存在测试临时配置之外。
pub(crate) fn assert_matches_fixture(
    case: &str,
    scale: &str,
    reference: &Path,
    actual: &Image,
    reproduction: &str,
) {
    let expected = Image::read(reference);
    let Err(difference) = compare(&expected, actual) else {
        return;
    };
    let root = std::env::var_os("ZHIJI_VISUAL_FAILURE_DIR")
        .map_or_else(|| PathBuf::from("target/visual-failures"), PathBuf::from);
    let name = case.strip_suffix(&format!("-{scale}x")).unwrap_or(case);
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let prefix = format!("{name}-{scale}x-{platform}");
    let reference_name = reference.file_name().unwrap_or_default().to_string_lossy();
    let details = format!(
        "Case: {case}\nScale: {scale}x\nPlatform: {platform}\nReference: tests/fixtures/visual/{reference_name} ({}x{})\nActual: {}x{} ({} RGBA bytes)\nComparison: {difference}\n\nReproduce from the repository root with an isolated ZHIJI_CONFIG_DIR.\n{reproduction}\n",
        expected.width,
        expected.height,
        actual.width,
        actual.height,
        actual.rgba.len(),
    );
    let save = || -> io::Result<PathBuf> {
        std::fs::create_dir_all(&root)?;
        let directory = tempfile::Builder::new()
            .prefix("mismatch-")
            .tempdir_in(&root)?
            .keep();
        let path = |suffix| directory.join(format!("{prefix}-{suffix}"));
        let mut details = details;
        std::fs::copy(reference, path("reference.png"))?;
        if rgba_len(actual.width, actual.height) == Some(actual.rgba.len()) {
            write_png(&path("actual.png"), actual)?;
            if let Some(diff) = difference_image(&expected, actual) {
                write_png(&path("diff.png"), &diff)?;
                details.push_str("\nDiff: brightness shows the maximum channel difference. Magenta marks missing pixels.\n");
            } else {
                details.push_str(
                    "\nDiff image omitted because the combined dimensions are too large.\n",
                );
            }
        } else {
            details.push_str(
                "\nActual and diff PNGs unavailable because the actual RGBA buffer is invalid.\n",
            );
        }
        std::fs::write(path("scene.txt"), details)?;
        Ok(directory)
    };
    match save() {
        Ok(directory) => panic!(
            "{case}: {difference}\nVisual evidence: {}",
            directory.display()
        ),
        Err(error) => panic!(
            "{case}: {difference}\nCould not save visual evidence in {}: {error}",
            root.display()
        ),
    }
}

/// 计算非空 RGBA 图片所需的字节数，拒绝溢出的尺寸。
fn rgba_len(width: u32, height: u32) -> Option<usize> {
    let len = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    (len > 0).then_some(len)
}

/// 用与导出测试相同的 RGBA 编码写入证据图。
fn write_png(path: &Path, image: &Image) -> io::Result<()> {
    rune::render::write_png(path, image.width, image.height, &image.rgba)
}

/// 共用左上原点。尺寸不同时给缺失区域着色，并限制画布不超过两张原图的像素总量。
fn difference_image(expected: &Image, actual: &Image) -> Option<Image> {
    let width = expected.width.max(actual.width);
    let height = expected.height.max(actual.height);
    let len = rgba_len(width, height)?;
    if len > expected.rgba.len().saturating_add(actual.rgba.len()) {
        return None;
    }
    let mut rgba = Vec::with_capacity(len);
    for y in 0..height {
        for x in 0..width {
            let color = match (pixel_at(expected, x, y), pixel_at(actual, x, y)) {
                (Some(left), Some(right)) => {
                    let delta = left
                        .iter()
                        .zip(right)
                        .map(|(a, b)| a.abs_diff(*b))
                        .max()
                        .unwrap_or(0);
                    [delta, delta, delta, 255]
                }
                (None, None) => [0, 0, 0, 255],
                _ => [255, 0, 255, 255],
            };
            rgba.extend(color);
        }
    }
    Some(Image {
        width,
        height,
        rgba,
    })
}

/// 按左上原点读取像素，尺寸范围外留空。
fn pixel_at(image: &Image, x: u32, y: u32) -> Option<&[u8]> {
    if x >= image.width || y >= image.height {
        return None;
    }
    let offset = (y as usize * image.width as usize + x as usize) * 4;
    image.rgba.get(offset..offset + 4)
}
