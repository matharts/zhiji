//! 当前命盘工作区的状态及跨功能事务协调。

use zhiji_core::{Branch, Input};

use crate::annotation::{MarkValidation, Marking};
use crate::chart::{ChartAppearance, InwardLabelPosition, SealAppearance};
use crate::color::Palette;
use crate::preferences::color_editor::{ColorEdit, ColorEditor};
use crate::preferences::settings::{
    AppearanceMode, ChineseVariant, DateModePreference, ExportScale, MotionMode, UiScale,
    WindowLayout, WorkspacePreferences,
};
use crate::session::Display;
use crate::session::{Action, DateChartInput, Session};

mod actions;
pub(crate) mod input;
mod keyboard;
mod snapshot;
mod state;
use state::{WorkspaceLayout, WorkspaceUi};
pub(crate) mod case_info;
pub(crate) mod comments;
pub(crate) mod view;
pub(crate) use snapshot::{
    DraftSnapshot, ImageSnapshot, RestoreError, ValidatedWorkspaceContent, WorkspaceContent,
};

pub(crate) struct Workspace {
    session: Session,
    /// 应用级全局默认显示开关；打开外部 `.ziwei` 不会覆盖此偏好。
    default_display: Display,
    /// 当前会话显示开关是否来自已打开的 `.ziwei` 文件覆盖。
    document_display_overridden: bool,
    marking: Marking,
    case_info: case_info::CaseInfo,
    comments: comments::Comments,
    color_editor: ColorEditor,
    input_editor: crate::workspace::input::InputEditor,
    preferences: WorkspacePreferences,
    layout: WorkspaceLayout,
    ui: WorkspaceUi,
}

/// 应用视图只读取呈现所需的小值，不取得工作区内部状态的写权限。
#[derive(Clone, Copy)]
pub(crate) struct WorkspacePresentation {
    sidebar_collapsed: bool,
    two_columns: bool,
    settings_open: bool,
    animate_chart_scale: bool,
}

impl WorkspacePresentation {
    /// 返回当前侧栏布局，修改必须通过工作区动作。
    pub(crate) fn sidebar_collapsed(self) -> bool {
        self.sidebar_collapsed
    }

    /// 返回当前列数选择，不开放可误写的投影字段。
    pub(crate) fn two_columns(self) -> bool {
        self.two_columns
    }

    /// 返回设置面板的当前显示状态。
    pub(crate) fn settings_open(self) -> bool {
        self.settings_open
    }

    /// 返回本次布局是否允许命盘尺寸过渡。
    pub(crate) fn animate_chart_scale(self) -> bool {
        self.animate_chart_scale
    }
}

impl Workspace {
    /// 将布局及临时交互状态投影为窗口组合所需的数据。
    pub(crate) fn presentation(&self) -> WorkspacePresentation {
        WorkspacePresentation {
            sidebar_collapsed: self.layout.sidebar_collapsed,
            two_columns: self.preferences.two_columns,
            settings_open: self.ui.settings_open,
            animate_chart_scale: self.ui.animate_chart_scale,
        }
    }

    /// 一次性借用工作区偏好，供应用层组装持久化投影。
    pub(crate) fn preferences(&self) -> WorkspacePreferences {
        self.preferences
    }

    /// 原生窗口调整尺寸时立即停止盘面布局动效。
    pub(crate) fn stop_layout_animation(&mut self) {
        self.ui.animate_chart_scale = false;
    }

    /// 借用当前主题标注，未选主题时沿用原有通用标注。
    pub(crate) fn marking(&self) -> &Marking {
        self.comments
            .active()
            .map_or(&self.marking, |entry| &entry.marking)
    }

    /// 让盘面、工具栏和快捷键共享当前主题的编辑器。
    fn marking_mut(&mut self) -> &mut Marking {
        self.comments
            .active_mut()
            .map_or(&mut self.marking, |entry| &mut entry.marking)
    }

    /// 累计当前编辑组以外的标注用量，包含所有隐藏标注。
    fn other_mark_usage(&self) -> MarkValidation {
        let active = self.comments.active_index();
        let mut usage = MarkValidation::default();
        if active.is_some() {
            usage = usage.count_layer(self.marking.marks());
        }
        self.comments.mark_usage(usage, active)
    }

    /// 标注写入入口按全部文档层更新额度，指针移动与文本输入本身无需累计。
    fn marking_edit(&mut self) -> &mut Marking {
        let usage = self.other_mark_usage();
        let marking = self.marking_mut();
        marking.set_other_usage(usage);
        marking
    }

    /// 提交当前文字标注，超限时保留输入框和用户输入。
    pub(crate) fn commit_annotation_text(&mut self) -> bool {
        self.marking().text().is_none() || self.marking_edit().commit_text()
    }

    /// 用户明确允许丢弃文档修改时，释放各层待处理的文字和笔画。
    pub(crate) fn discard_pending_annotation_edits(&mut self) {
        self.marking_mut().cancel_text();
        self.marking.discard_draw();
        self.comments.discard_draws();
    }

    /// 为替换或退出而保存时，打开保有未提交笔画的层，让用户先处理笔画。
    pub(crate) fn reveal_rejected_annotation_draw(&mut self) -> bool {
        if self.marking().has_rejected_draw() {
            return true;
        }
        if self.marking.has_rejected_draw() {
            return self.select_comment(None);
        }
        let Some(index) = self.comments.rejected_draw_index() else {
            return false;
        };
        if !self.comments.visible {
            self.toggle_comments();
        }
        self.select_comment(Some(index))
    }

    /// 修正其他标注后尝试提交刚才保留的完整笔画。
    pub(crate) fn retry_annotation_draw(&mut self) {
        self.marking_edit().retry_draw();
    }

    /// 按整份文档当前额度保留拒绝笔画的前段。
    pub(crate) fn shorten_annotation_draw(&mut self) {
        self.marking_edit().shorten_draw();
    }

    /// 至少还有一个笔画点的额度时才能保留未提交笔画的前段。
    pub(crate) fn has_annotation_point_room(&self) -> bool {
        self.other_mark_usage()
            .count_layer(self.marking().marks())
            .points_for_new_mark()
            > 0
    }

    /// 放弃未提交的笔画，不改变已提交的标注。
    pub(crate) fn discard_annotation_draw(&mut self) -> bool {
        self.marking_mut().discard_draw()
    }

    /// 只开放自定义颜色文本框的受控编辑入口。
    pub(crate) fn marking_color_edit(&mut self) -> &mut rune::TextEdit {
        &mut self.marking_mut().custom_color.edit
    }

    /// 返回当前生效的实际昼夜模式。
    pub(crate) fn night_mode(&self) -> bool {
        self.ui.night
    }

    #[cfg(test)]
    /// 为测试同时指定外观偏好和实际昼夜状态。
    pub(crate) fn set_night_mode(&mut self, night: bool) {
        self.ui.night = night;
        self.preferences.appearance = if night {
            AppearanceMode::Dark
        } else {
            AppearanceMode::Light
        };
    }

    /// 同步系统深色环境并在实际昼夜变化时返回真，不改变用户选择的外观模式。
    pub(crate) fn sync_system_dark(&mut self, system_dark: bool) -> bool {
        let night = self.preferences.appearance.resolve(system_dark);
        let changed = self.ui.night != night;
        self.ui.system_dark = system_dark;
        self.ui.night = night;
        changed
    }

    /// 读取用户选择的外观模式。
    pub(crate) fn appearance(&self) -> AppearanceMode {
        self.preferences.appearance
    }

    /// 更改外观偏好并立即按最近观测到的系统环境解析实际昼夜状态。
    pub(crate) fn set_appearance(&mut self, appearance: AppearanceMode) {
        self.preferences.appearance = appearance;
        self.ui.night = appearance.resolve(self.ui.system_dark);
    }

    /// 应用来因印章偏好，范围为应用当前外观与图片输出。
    pub(crate) fn set_seal_appearance(&mut self, appearance: SealAppearance) {
        self.edit_colors().close_color();
        self.preferences.seal_appearance = appearance;
    }

    /// 读取动态效果偏好。
    pub(crate) fn motion(&self) -> MotionMode {
        self.preferences.motion
    }

    /// 更新动态效果偏好，实际动画是否启用由视图结合环境决定。
    pub(crate) fn set_motion(&mut self, motion: MotionMode) {
        self.preferences.motion = motion;
    }

    #[cfg(test)]
    /// 读取日期取数面板的默认输入方式，供测试核对偏好应用结果。
    pub(crate) fn default_date_mode(&self) -> DateModePreference {
        self.preferences.date_mode
    }

    /// 默认方式变化时标记下次打开取数面板应用，不打断当前编辑。
    pub(crate) fn set_default_date_mode(&mut self, mode: DateModePreference) {
        if self.preferences.date_mode != mode {
            self.ui.apply_default_date_mode_on_next_open = true;
        }
        self.preferences.date_mode = mode;
    }

    /// 读取界面字号倍率选项。
    pub(crate) fn ui_scale(&self) -> UiScale {
        self.preferences.ui_scale
    }

    /// 更新界面字号选项，不改变命盘和标注几何。
    pub(crate) fn set_ui_scale(&mut self, scale: UiScale) {
        self.preferences.ui_scale = scale;
    }

    /// 读取界面简繁体用字标准。
    pub(crate) fn chinese_variant(&self) -> ChineseVariant {
        self.preferences.chinese_variant
    }

    /// 更新界面简繁体用字标准，字体语言由应用层同步，不联动命盘用字。
    pub(crate) fn set_chinese_variant(&mut self, variant: ChineseVariant) {
        self.preferences.chinese_variant = variant;
    }

    /// 更新命盘用字，不改变界面文案、原始排盘数据或用户标注。
    pub(crate) fn set_chart_chinese_variant(&mut self, variant: ChineseVariant) {
        self.preferences.chart_chinese_variant = variant;
    }

    /// 更新屏幕、复制和导出共用的向心标记位置。
    pub(crate) fn set_inward_label_position(&mut self, position: InwardLabelPosition) {
        self.preferences.inward_label_position = position;
    }

    #[cfg(test)]
    /// 判断启动时是否恢复上次布局，供测试核对持久化结果。
    pub(crate) fn restore_layout(&self) -> bool {
        self.preferences.restore_layout
    }

    /// 更新布局恢复偏好。
    pub(crate) fn set_restore_layout(&mut self, restore: bool) {
        self.preferences.restore_layout = restore;
    }

    #[cfg(test)]
    /// 判断是否跨启动记忆命盘显示开关，供测试核对持久化结果。
    pub(crate) fn remember_display(&self) -> bool {
        self.preferences.remember_display
    }

    /// 更新显示记忆偏好，不立即重置当前开关。
    pub(crate) fn set_remember_display(&mut self, remember: bool) {
        self.preferences.remember_display = remember;
    }

    /// 读取图片导出倍率选项。
    pub(crate) fn export_scale(&self) -> ExportScale {
        self.preferences.export_scale
    }

    /// 更新后续图片导出的倍率，不改变已发起任务的快照。
    pub(crate) fn set_export_scale(&mut self, scale: ExportScale) {
        self.preferences.export_scale = scale;
    }

    /// 捕获工作区侧栏状态，窗口尺寸与位置由应用层另行补齐。
    pub(crate) fn layout(&self) -> WindowLayout {
        WindowLayout {
            size: None,
            position: None,
            sidebar_collapsed: self.layout.sidebar_collapsed,
        }
    }

    /// 恢复工作区布局选项，不直接操作原生窗口。
    pub(crate) fn apply_layout(&mut self, layout: WindowLayout) {
        self.layout.sidebar_collapsed = layout.sidebar_collapsed;
    }
    /// 读取晚子时排盘生日是否按次日处理。
    pub(crate) fn late_zi_next(&self) -> bool {
        self.input_editor.late_zi_next()
    }
    /// 更新晚子换日规则并由编辑器维护受影响的候选状态。
    pub(crate) fn set_late_zi_next(&mut self, value: bool) {
        self.input_editor.set_late_zi_next(value);
    }
    /// 读取四柱日柱是否在子初换日。
    pub(crate) fn pillar_day_start_zi(&self) -> bool {
        self.input_editor.pillar_day_start_zi()
    }
    /// 更新四柱日界规则，后续计算使用新规则。
    pub(crate) fn set_pillar_day_start_zi(&mut self, value: bool) {
        self.input_editor.set_pillar_day_start_zi(value);
    }

    /// 判断是否显示恢复默认偏好的确认界面。
    pub(crate) fn reset_confirmation(&self) -> bool {
        self.ui.reset_confirmation
    }

    /// 控制恢复默认确认界面的显示状态。
    pub(crate) fn set_reset_confirmation(&mut self, open: bool) {
        self.ui.reset_confirmation = open;
    }

    /// 借用应用级全局默认显示开关，供偏好持久化使用。
    pub(crate) fn default_display(&self) -> &Display {
        &self.default_display
    }

    /// 将全局配色应用到当前会话；盘面配色不随 `.ziwei` 文件保存或覆盖。
    pub(crate) fn set_palette(&mut self, palette: Palette) {
        self.session.set_palette(palette);
    }

    /// 将加载、重载或恢复默认的全局显示偏好同步至默认状态与当前会话。
    pub(crate) fn set_display(&mut self, display: Display) {
        self.default_display = display.clone();
        self.session.set_display(display);
        self.document_display_overridden = false;
    }

    /// 恢复设置时收尾临时编辑，并在下次取数时应用默认方式；不改文档内容。
    pub(crate) fn finish_preferences_reset(&mut self) {
        self.edit_colors().close_color();
        self.ui.reset_confirmation = false;
        self.ui.apply_default_date_mode_on_next_open = true;
    }
    /// 从排盘输入创建独立工作区，日期编辑器以本地今天初始化。
    pub(crate) fn with_input(input: Input) -> Self {
        let input_editor = crate::workspace::input::InputEditor::new(
            crate::workspace::input::clock::today(),
            input.gender,
        );
        Self {
            session: Session::with_input(input),
            default_display: Display::default(),
            document_display_overridden: false,
            marking: Marking::default(),
            case_info: case_info::CaseInfo::default(),
            comments: comments::Comments::default(),
            color_editor: ColorEditor::default(),
            input_editor,
            preferences: WorkspacePreferences::default(),
            layout: WorkspaceLayout::default(),
            ui: WorkspaceUi::default(),
        }
    }

    /// 借用已生效会话，避免视图维护另一份领域状态。
    pub(crate) fn session(&self) -> &Session {
        &self.session
    }

    /// 按给定昼夜状态组合盘面外观，供只读视图直接使用当前帧已解析的主题。
    pub(crate) fn chart_appearance_for(&self, night: bool) -> ChartAppearance {
        ChartAppearance {
            night,
            chinese_variant: self.preferences.chart_chinese_variant,
            inward_label_position: self.preferences.inward_label_position,
            seal: self.preferences.seal_appearance,
        }
    }

    /// 取得屏幕当前的盘面外观，图片捕获时冻结同一组参数。
    pub(crate) fn chart_appearance(&self) -> ChartAppearance {
        self.chart_appearance_for(self.night_mode())
    }

    /// 冻结命盘、可见标注和实际主题，隐藏标注不进入图片。
    fn image_snapshot(&self) -> ImageSnapshot {
        ImageSnapshot::new(
            self.session.snapshot(),
            self.marking().visible_marks().to_vec(),
            self.chart_appearance(),
            self.chinese_variant(),
        )
    }

    /// 提交颜色和文字编辑、关闭标注面板后冻结导出图片。
    pub(crate) fn capture_export_image(&mut self) -> ImageSnapshot {
        self.finish_transient_edits();
        self.image_snapshot()
    }

    /// 提交文字并关闭标注面板后冻结复制图片，保留颜色编辑器状态。
    pub(crate) fn capture_copy_image(&mut self) -> ImageSnapshot {
        self.commit_text_and_close_marking_palette();
        self.image_snapshot()
    }

    /// 捕获当前文档内容，不主动结束临时编辑。
    pub(crate) fn draft_snapshot(&self) -> DraftSnapshot {
        DraftSnapshot::capture(&self.session, &self.marking, self.comments.entries())
    }

    /// 比较当前文档和快照，待处理的文字和笔画也视为未保存修改。
    pub(crate) fn matches_draft(&self, snapshot: &DraftSnapshot) -> bool {
        !self.marking().has_pending_text_changes()
            && !self.marking.has_rejected_draw()
            && snapshot.matches(&self.session, &self.marking, self.comments.entries())
    }

    /// 结束临时编辑并冻结包含隐藏标注在内的完整草稿。
    pub(crate) fn capture_draft(&mut self) -> DraftSnapshot {
        self.finish_transient_edits();
        self.draft_snapshot()
    }

    /// 同时借用编辑器、全局飞宫配色和来因印章偏好。
    pub(crate) fn edit_colors(&mut self) -> ColorEdit<'_> {
        self.color_editor.with_colors(
            self.session.palette_mut(),
            &mut self.preferences.seal_appearance,
        )
    }

    /// 借用颜色弹层及字段的临时编辑状态。
    pub(crate) fn color_editor(&self) -> &ColorEditor {
        &self.color_editor
    }

    /// 更新颜色字段的指针悬停状态，供相邻控件交互判断。
    pub(crate) fn set_color_field_hover(
        &mut self,
        field: crate::preferences::color_editor::ColorField,
        inside: bool,
    ) {
        self.color_editor.set_field_hover(field, inside);
    }

    /// 将窗口唤醒能力分发给标注历史和日期后台任务。
    pub(crate) fn set_waker(&mut self, waker: rune::Waker) {
        self.marking.set_waker(waker.clone());
        self.comments.set_waker(waker.clone());
        self.input_editor.set_waker(waker);
    }

    /// 接收标注历史转存结果，返回是否需要刷新。
    pub(crate) fn poll_history(&mut self) -> bool {
        if self.marking.history_pending() {
            let usage = self.comments.mark_usage(MarkValidation::default(), None);
            self.marking.set_other_usage(usage);
        }
        self.marking.poll_history() | self.comments.poll_history(&self.marking)
    }

    /// 接收日期反推结果，过期请求由编辑器拒绝提交。
    pub(crate) fn poll_input(&mut self) -> bool {
        self.input_editor.poll_reverse()
    }

    /// 包含正在取消的反推线程，保证关闭面板后仍能完成回收。
    pub(crate) fn input_working(&self) -> bool {
        self.input_editor.is_working()
    }

    #[cfg(test)]
    /// 为单元测试借用标注状态。
    pub(crate) fn marking_for_test(&self) -> &Marking {
        self.marking()
    }

    #[cfg(test)]
    /// 为单元测试提供标注编辑入口。
    pub(crate) fn marking_mut_for_test(&mut self) -> &mut Marking {
        self.marking_edit()
    }

    fn commit_text_and_close_marking_palette(&mut self) -> bool {
        let committed = self.commit_annotation_text();
        self.marking_mut().close_palette();
        committed
    }

    /// 保存、导出及弹层入口先提交颜色，再提交文字并关闭标注面板。
    pub(crate) fn finish_transient_edits(&mut self) -> bool {
        self.edit_colors().close_color();
        self.commit_text_and_close_marking_palette()
    }

    /// 结束颜色编辑后切换标注工具。
    fn select_marking_tool(&mut self, tool: crate::annotation::Tool) {
        self.edit_colors().close_color();
        self.comments.preview = None;
        self.marking_edit().select(tool);
    }

    /// 提交临时编辑后应用单个排盘或显示动作。
    /// 仅当当前未打开外部命例覆盖时，纯显示开关的修改才同步到全局默认显示。
    pub(crate) fn apply(&mut self, action: Action) {
        self.finish_transient_edits();
        let edits_default_display = matches!(
            action,
            Action::Toggle(flag) if !matches!(flag, crate::session::Visibility::LocationStars)
        ) || matches!(
            action,
            Action::ToggleAll(_) | Action::ToggleTransformation(_, _) | Action::SetSelfDirection(_)
        );
        if self.session.apply(action) && !self.document_display_overridden && edits_default_display
        {
            self.default_display = self.session.display().clone();
        }
    }

    /// 校验生年干支后结束临时编辑，并一次性安装日期取数结果。
    #[cfg(test)]
    pub(crate) fn apply_date_input(&mut self, value: DateChartInput) {
        self.apply_date_input_with_source(value, None);
    }

    /// 取走最近一次日期取数的来源记录。
    pub(crate) fn take_last_input_source(&mut self) -> Option<crate::session::CaseSource> {
        self.input_editor.take_last_source()
    }

    /// 校验生年干支后结束临时编辑，并连同可选来源记录一并应用。
    pub(crate) fn apply_date_input_with_source(
        &mut self,
        value: DateChartInput,
        source: Option<crate::session::CaseSource>,
    ) {
        if !value.has_valid_birth_pair() {
            return;
        }
        self.finish_transient_edits();
        self.session.apply_date_input(value);
        if source.is_some() {
            self.session.set_source(source);
        }
    }

    /// 更新当前命例元信息（如保存落盘时补齐的编号和时间戳）。
    pub(crate) fn set_case_meta(&mut self, meta: crate::session::CaseMeta) {
        self.session.set_meta(meta);
    }

    /// 清空当前排盘、飞宫、标注和批注，保留全局配色并从全局默认显示开关创建新空白命例。
    pub(crate) fn start_new_document(&mut self) -> DraftSnapshot {
        self.finish_transient_edits();
        self.dismiss_menus();
        self.document_display_overridden = false;
        let palette = self.session.palette().clone();
        let display = self.default_display.clone();
        let input = Input::default();
        let gender = input.gender;
        let late_zi_next = self.input_editor.late_zi_next();
        let pillar_day_start_zi = self.input_editor.pillar_day_start_zi();
        let mut session = Session::with_input(input);
        session.set_palette(palette);
        session.set_display(display);
        self.session = session;
        self.marking.restore(Vec::new(), true);
        self.comments.restore(Vec::new());
        self.case_info.close();
        self.color_editor = ColorEditor::default();
        let mut input_editor = crate::workspace::input::InputEditor::new(
            crate::workspace::input::clock::today(),
            gender,
        );
        input_editor.set_late_zi_next(late_zi_next);
        input_editor.set_pillar_day_start_zi(pillar_day_start_zi);
        self.input_editor = input_editor;
        self.ui.reset_confirmation = false;
        self.draft_snapshot()
    }

    /// 清空排盘选项，保留配色和标注。
    pub(crate) fn reset_chart_input(&mut self) {
        self.finish_transient_edits();
        self.session.reset_input();
    }

    /// 提交文字和颜色后切换飞宫，避免暂存编辑与盘面动作交错。
    pub(crate) fn toggle_flying(&mut self, branch: Branch) {
        self.commit_annotation_text();
        self.edit_colors().close_color();
        self.session.toggle_flying(branch);
    }

    /// 切换设置面板，结束编辑并关闭重置确认。
    pub(crate) fn set_settings_open(&mut self, open: bool) {
        self.finish_transient_edits();
        self.ui.reset_confirmation = false;
        self.ui.settings_open = open;
    }

    /// 返回当前设置分类。
    pub(crate) fn settings_category(&self) -> crate::preferences::Category {
        self.ui.settings_category
    }

    /// 分类变化时提交颜色并关闭重置确认。
    pub(crate) fn set_settings_category(&mut self, category: crate::preferences::Category) {
        if self.ui.settings_category != category {
            self.edit_colors().close_color();
            self.ui.reset_confirmation = false;
            self.ui.settings_category = category;
        }
    }

    /// 打开日期取数面板并同步性别，仅在需要时应用默认输入方式。
    pub(crate) fn open_input_editor(&mut self) {
        self.finish_transient_edits();
        self.input_editor.open(self.session.input().gender);
        if self.ui.apply_default_date_mode_on_next_open {
            self.ui.apply_default_date_mode_on_next_open = false;
            self.input_editor
                .set_mode(self.preferences.date_mode.into());
        }
    }

    /// 判断日期取数是否正在独占工作区交互。
    pub(crate) fn input_editor_open(&self) -> bool {
        self.input_editor.is_open()
    }

    #[cfg(any(test, feature = "visual-test"))]
    /// 用测试输入替换会话并清理相关临时编辑，不重建整个工作区。
    pub(crate) fn reset_chart(&mut self, input: Input) {
        self.commit_text_and_close_marking_palette();
        self.session = Session::with_input(input);
        self.color_editor = ColorEditor::default();
    }

    /// 从已校验命例重建会话并一次性替换内容，保留全局配色且不改写全局默认显示偏好和布局。
    pub(crate) fn restore(&mut self, validated: ValidatedWorkspaceContent) {
        let WorkspaceContent {
            meta,
            input,
            display,
            flying,
            marks,
            visible,
            comments,
        } = validated.into_content();
        let palette = self.session.palette().clone();
        let mut session = Session::restore(input, display, flying, meta);
        session.set_palette(palette);
        self.dismiss_menus();
        self.session = session;
        self.document_display_overridden = true;
        self.marking.restore(marks.into_inner(), visible);
        self.comments.restore(comments);
        self.case_info.close();
        self.color_editor = ColorEditor::default();
        self.ui.settings_open = false;
    }

    /// 批注存在时保留索引入口，关闭索引只影响查看状态。
    pub(crate) fn has_comments(&self) -> bool {
        !self.comments.entries().is_empty()
    }

    /// 判断是否在盘面左侧显示批注索引。
    pub(crate) fn comments_visible(&self) -> bool {
        self.comments.visible
    }

    /// 收起索引时回到通用标注，重新展开时恢复上次选中的主题。
    pub(crate) fn toggle_comments(&mut self) {
        if !self.marking_edit().finish_layer_edit() {
            return;
        }
        self.comments.visible = self.has_comments() && !self.comments.visible;
        self.comments.preview = None;
    }

    /// 提交原组的文字，再切换到指定主题或通用标注。
    fn select_comment(&mut self, index: Option<usize>) -> bool {
        if index.is_some_and(|index| index >= self.comments.entries().len()) {
            return false;
        }
        if self.comments.selected != index {
            if !self.marking_edit().finish_layer_edit() {
                return false;
            }
            self.dismiss_menus();
            self.comments.selected = index;
        }
        self.comments.preview = None;
        true
    }

    /// 批注正文尚未写入文档，退出前应让用户完成或取消这次编辑。
    pub(crate) fn has_pending_comment_edits(&self) -> bool {
        match self.comments.dialog().0 {
            comments::Dialog::Adding(editor) => {
                !editor.title.text.is_empty() || !editor.body.text.is_empty()
            }
            comments::Dialog::Editing { index, editor } => {
                let entry = &self.comments.entries()[*index];
                editor.title.text != entry.title || editor.body.text != entry.body
            }
            _ => false,
        }
    }

    /// 文档快捷键与外部文件操作应等待批注对话框结束。
    pub(crate) fn comment_dialog_open(&self) -> bool {
        self.comments.dialog_open()
    }

    /// 文档快捷键与外部文件操作应等待命例信息对话框结束。
    pub(crate) fn case_info_dialog_open(&self) -> bool {
        self.case_info.is_open()
    }

    /// 命例信息尚未提交到会话，退出或更新重启前应等待用户完成或取消。
    pub(crate) fn has_pending_case_info_edits(&self) -> bool {
        self.case_info.has_pending_edits()
    }

    /// 打开命例信息弹窗，先收起菜单并结束临时标注/颜色编辑。
    pub(crate) fn open_case_info(&mut self, return_focus: impl Into<String>) -> bool {
        self.dismiss_menus();
        self.finish_transient_edits();
        self.case_info
            .open(self.session.meta(), return_focus.into())
    }

    /// 校验并提交命例信息编辑至会话元信息，自动纳入未保存差异对比。
    pub(crate) fn commit_case_info(&mut self, revision: case_info::CaseInfoRevision) -> bool {
        let Some(meta) = self.case_info.commit(revision, self.session.meta()) else {
            return false;
        };
        self.session.set_meta(meta);
        true
    }

    /// 提交当前命例信息修改后，按起盘来源预填并打开日期取数面板。
    pub(crate) fn prefill_input_from_case_info(
        &mut self,
        revision: case_info::CaseInfoRevision,
    ) -> bool {
        if !self.commit_case_info(revision) {
            return false;
        }
        let Some(source) = self.session.meta().source.clone() else {
            return false;
        };
        self.ui.apply_default_date_mode_on_next_open = false;
        self.input_editor
            .open_from_source(self.session.input().gender, &source)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/workspace/capture.rs"]
mod tests;

#[cfg(test)]
#[path = "../../tests/unit/workspace/actions.rs"]
mod action_tests;

#[cfg(test)]
#[path = "../../tests/unit/workspace/restore.rs"]
mod restore_tests;
