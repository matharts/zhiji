//! v4 草稿、窗口命中和离屏输出共用的命盘坐标。

use rune::{PointerEvent, PointerPress};

pub(crate) const SIZE: f32 = 660.0;

/// 未缩放的命盘点，与 v4 草稿和标注几何使用的点位一致。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChartPoint([f32; 2]);

impl ChartPoint {
    pub(crate) const fn new(position: [f32; 2]) -> Self {
        Self(position)
    }

    /// Rune 已把窗口位置换算为元素局部点；这里只补上子元素在命盘上的原点。
    pub(crate) fn from_element(pointer: PointerEvent, origin: [f32; 2]) -> Self {
        Self([origin[0] + pointer.x, origin[1] + pointer.y])
    }

    pub(crate) const fn xy(self) -> [f32; 2] {
        self.0
    }
}

/// 同一次右键的窗口锚点和未缩放的批注落点。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChartMenuAnchor {
    pub(crate) window: PointerPress,
    pub(crate) chart: ChartPoint,
}

impl ChartMenuAnchor {
    pub(crate) fn from_element(pointer: PointerEvent, origin: [f32; 2]) -> Self {
        Self {
            window: pointer.window(),
            chart: ChartPoint::from_element(pointer, origin),
        }
    }
}

/// 离屏每个命盘点占用的像素数，视图倍率和图像边长共同使用这个值。
pub(crate) struct RasterScale(u32);

impl RasterScale {
    pub(crate) fn new(requested: u32) -> Self {
        Self(requested.clamp(1, 3))
    }

    pub(crate) fn pixels_per_point(&self) -> f32 {
        self.0 as f32
    }

    pub(crate) fn pixel_side(&self) -> u32 {
        SIZE as u32 * self.0
    }
}

#[cfg(test)]
mod tests {
    use super::{ChartMenuAnchor, RasterScale};
    use rune::{PointerEvent, PointerPress};

    #[test]
    fn element_origin_only_changes_the_chart_position() {
        let mut pointer = PointerEvent::default();
        pointer.x = 12.5;
        pointer.y = 18.0;
        pointer.window_x = 200.0;
        pointer.window_y = 350.0;

        let anchor = ChartMenuAnchor::from_element(pointer, [180.0, 30.0]);
        assert_eq!(anchor.chart.xy(), [192.5, 48.0]);
        assert_eq!(anchor.window, PointerPress { x: 200.0, y: 350.0 });
    }

    #[test]
    fn raster_scale_clamps_both_layout_and_pixel_size() {
        for (requested, expected) in [(0, 1), (2, 2), (u32::MAX, 3)] {
            let scale = RasterScale::new(requested);
            assert_eq!(scale.pixels_per_point(), expected as f32);
            assert_eq!(scale.pixel_side(), 660 * expected);
        }
    }
}
