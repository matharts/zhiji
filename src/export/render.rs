//! 离屏命盘绘制及 PNG 文件提交的后台入口。

use std::path::Path;
use std::sync::Arc;

use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Cx, El, Env, FontSmoothing, Runtime};

use crate::chart::{RasterScale, SIZE};

pub(super) use crate::workspace::ImageSnapshot as Snapshot;

struct ExportView {
    snapshot: Snapshot,
    seal_images: &'static crate::chart::SealImages,
}

/// 只从冻结快照组合命盘和标注，避免导出受到后续编辑影响。
fn view(state: &ExportView, cx: &mut Cx<ExportView>) -> El {
    let appearance = state.snapshot.appearance();
    let chart = crate::chart::render(
        state.snapshot.view(),
        Some(state.seal_images),
        cx.env().scale,
        appearance,
    );
    crate::annotation::annotate(chart, state.snapshot.annotations().iter(), appearance.night)
}

pub(super) struct Raster {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Vec<u8>,
}

enum RasterStage {
    TextSetup,
    Layout,
    Device,
    Submit,
    Readback,
}

/// 使用独立离屏运行时渲染 RGBA，倍率限制为 1 至 3 倍。
pub(super) fn rasterize(snapshot: Snapshot, scale: u32) -> Result<Raster, String> {
    rasterize_with_checkpoints(snapshot, scale, |_| {})
}

/// 测量沿用同一条渲染路径，普通调用传入空回调。
fn rasterize_with_checkpoints(
    snapshot: Snapshot,
    scale: u32,
    mut checkpoint: impl FnMut(RasterStage),
) -> Result<Raster, String> {
    let scale = RasterScale::new(scale);
    let language = snapshot.chinese_variant().tag();
    let state = ExportView {
        snapshot,
        seal_images: crate::chart::seal_images(Arc::new(|| {})),
    };
    let text = crate::fonts::text_system(language);
    checkpoint(RasterStage::TextSetup);
    let mut runtime = {
        // 只固定视图构建和文字排版阶段，GPU 准备、绘制与读回不占用界面语言锁。
        let _language = crate::fonts::language_scope(language);
        let _locale = crate::i18n::scope(state.snapshot.chinese_variant());
        let mut runtime = Runtime::with_text(
            state,
            view,
            (SIZE, SIZE),
            Env::new(false, scale.pixels_per_point()),
            text,
        );
        runtime.set_font_smoothing(FontSmoothing::Off);
        runtime.set_srgb_blend(true);
        runtime.frame(0.0);
        runtime
    };
    checkpoint(RasterStage::Layout);

    let gpu = Gpu::try_new(Gpu::instance(), None)?;
    checkpoint(RasterStage::Device);
    let format = OFFSCREEN_FORMAT.remove_srgb_suffix();
    let pixels = scale.pixel_side();
    let target = Offscreen::with_format(&gpu.device, pixels, pixels, format);
    let mut renderer = Renderer::new(&gpu.device, format);
    renderer.set_srgb_blend(true);
    renderer.upload_images(&gpu.device, &gpu.queue, &mut runtime.images);
    renderer.prepare(
        &gpu.device,
        &gpu.queue,
        &mut runtime.text.atlas,
        &runtime.instances,
        (pixels, pixels),
    );
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    renderer.draw(&mut encoder, &target.view, runtime.clear_color());
    target.copy(&mut encoder);
    renderer.submit(&gpu.queue, encoder);
    checkpoint(RasterStage::Submit);
    let rgba = target.read(&gpu.device);
    checkpoint(RasterStage::Readback);
    Ok(Raster {
        width: pixels,
        height: pixels,
        rgba,
    })
}

/// 在绘制前后检查取消，再将完整像素提交到不覆盖的文件保存流程。
pub(super) fn save(
    snapshot: Snapshot,
    path: &Path,
    rasterize: super::Rasterizer,
    scale: u32,
    control: &super::CommitControl,
) -> Result<super::file::Outcome, super::ExportError> {
    if control.is_cancelled() {
        return Err(super::ExportError::Cancelled);
    }
    let raster = rasterize(snapshot, scale).map_err(super::ExportError::Render)?;
    if control.is_cancelled() {
        return Err(super::ExportError::Cancelled);
    }
    super::file::write_new(path, raster.width, raster.height, &raster.rgba, control)
}

#[cfg(test)]
#[path = "../../tests/unit/export/render.rs"]
mod tests;
