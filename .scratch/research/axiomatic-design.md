# 知几功能需求与公理设计分析

以桌面应用 `ffead35` 为重构前样本。在包含草稿保存和重新打开的核心工作流中，**设计矩阵不是下三角矩阵，重排行列也不能把这组六个 FR 和 DP 排成对角非零的下三角矩阵**。在同一工作区内，固定偏好、完成临时编辑，只看取数、排盘、看盘、标注和输出图片时，矩阵可以按这五项排成下三角。草稿读取与工作区恢复分开后的矩阵见[重构后的设计矩阵](#重构后的设计矩阵)。

## 功能需求与设计参数

用户的总体需求是建立一张可研习的紫微命盘，记录分析，并能接着编辑或把结果分享出去。FR 表达用户可验证的结果，DP 表达实现该结果的主要设计机制。下表从本版桌面行为逆向提取，范围覆盖命盘工作区和草稿往返。日期输入所用的性别、历法规则与默认偏好视为给定条件。依据见[项目说明](../../README.md#知几--zhiji)、[使用帮助](../../docs/user-guide.md)和[领域规则](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/domain.md)。

| 功能需求（FR） | 当前设计参数（DP） | 实现依据 |
| --- | --- | --- |
| **FR1 取得排盘参数。** 通过公历、农历、干支反推或紫占生成一组可应用的参数。反推与重复当地时刻可先选择候选，公历可按所选出生地校正。 | **DP1 取数策略。** 日期编辑器、历法与时区计算、随机或当前时间、确认后输出 `DateChartInput`。 | [日期取数规则](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/domain.md#日期取数规则)、[日期提交契约](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/session/mod.rs#L32) |
| **FR2 建立和修改当前命盘。** 支持手动输入、部分输入、日期回填和排盘重置，得到对应的十二宫、星曜、大限、流年与飞宫。 | **DP2 排盘会话。** `Session` 管理生效的 `Input`、重算和联动，`zhiji_core` 计算 `Chart`。位星开关按现状属于计算输入。 | [手动输入与显示](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/domain.md#手动输入与显示)、[排盘联动](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/session/mod.rs#L213)、[排盘计算](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/crates/zhiji_core/src/lib.rs#L266) |
| **FR3 按需要查看盘面。** 控制星曜或四化信息的显示、配色和工作区布局，在对应位置阅读命盘。 | **DP3 盘面呈现。** 纯显示配置、盘面配色、基准盘面几何和屏幕缩放，使用 `ChartView` 绘制命盘本身。 | [只读命盘视图](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/session/mod.rs#L133)、[画板缩放](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/workspace/view/chart_workspace.rs#L324)、[界面规范](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/interface.md#布局与交互) |
| **FR4 在对应盘面位置记录和查看分析。** 创建、编辑、显示或隐藏图形和文字，撤销或重做，在通用标注和带主题、判断的批注组之间切换。 | **DP4 标注与批注。** `Marking` 和批注分组保存数据与历史，标注层共享盘面基准坐标，通过局部指针坐标命中、绘制。 | [标注与图片](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/domain.md#标注与图片)、[标注交互层](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/workspace/view/chart_workspace.rs#L178) |
| **FR5 保留并继续编辑一份草稿。** 新建、打开、保存或另存，恢复排盘、盘面显示、配色、飞宫和各组标注；替换前处理未保存内容，拒绝无效文件。 | **DP5 文档往返。** `.ziwei` v4 的捕获及校验规则、保存基线、文件事务，以及把校验后的内容安装到当前工作区的恢复策略。 | [草稿格式](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/domain.md#草稿格式)、[文件意图完成入口](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/app/files.rs#L284)、[恢复入口](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/workspace/mod.rs#L531) |
| **FR6 分享当前盘面。** 将命盘和当前组的可见标注导出为 PNG 或复制为图片。 | **DP6 图片输出。** 发起时冻结 `ImageSnapshot`，由离屏绘制生成图像，再写入文件或剪贴板。 | [图片快照](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/workspace/mod.rs#L312)、[离屏绘制](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/export/render.rs#L16)、[输出行为](../../docs/user-guide.md#标注与图片) |

桌面端还提供下列功能。它们用于确定本分析的外部条件或辅助流程，核心矩阵按上表六项建模。

| 功能需求 | 设计参数与依据 |
| --- | --- |
| 保留下次启动使用的偏好，应用外观、简繁、字号、动效、排盘规则、布局记忆和导出倍率。 | 设置变更路由与 `settings.json` 保存队列。[设置状态与事务](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/architecture.md#状态与事务) |
| 从系统入口进入或恢复工作区，并在退出或更换文档前保护当前工作。 | 原生入口、单实例转发、未保存确认与关闭收尾。[系统菜单与窗口生命周期](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/interface.md#系统菜单与窗口生命周期) |
| 通过键盘和辅助技术操作，输入和弹层按当前焦点处理。 | Rune 组件的语义、焦点、按键优先级和原生文字输入。[键盘与无障碍](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/interface.md#键盘与无障碍) |
| 离线查阅帮助与快捷键，查看或复制环境信息、访问诊断与反馈入口。 | 内嵌指南、关于页、本地诊断和预填问题页。[设置与退出](../../docs/user-guide.md#设置与退出) |
| 在对应安装渠道获取新版，并在安全收尾后重启安装。 | 更新状态机、签名验证、平台安装器和共享退出流程。[更新与关闭](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/architecture.md#后台任务与关闭) |
| 查看、跳过或重播首次开场。 | 首次运行记录、可跳过的动画及减少动态效果设置。[首次启动动画](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/interface.md#首次启动动画) |

## 公理一 · 保持功能需求独立

设计方程写作 `{FR} = [A]{DP}`。行是功能需求，列是设计参数。这里用 `X` 表示该 DP 对该 FR 所要求的输出有直接作用，`0` 表示在本分析的边界内没有直接作用。经中间状态传递的影响只在直接接口上记一次。对角矩阵允许独立设置每个 DP。对角非零的下三角矩阵允许按从上到下的顺序设置 DP，后设的参数不会破坏前面已满足的 FR。该顺序描述设计参数之间的关系，用户仍可按工作需要自由选择操作顺序。[Suh，MIT 2.882，第 1 章 §1.5–1.6](https://web.mit.edu/2.882/www/chapter1/chapter1.htm)

|  | DP1 取数 | DP2 排盘 | DP3 呈现 | DP4 标注 | DP5 草稿 | DP6 图片 |
| --- | :---: | :---: | :---: | :---: | :---: | :---: |
| **FR1 取得参数** | X | 0 | 0 | 0 | 0 | 0 |
| **FR2 建立命盘** | X | X | 0 | 0 | **X** | 0 |
| **FR3 查看盘面** | 0 | X | X | 0 | **X** | 0 |
| **FR4 记录分析** | 0 | 0 | X | X | **X** | 0 |
| **FR5 草稿续编** | 0 | X | X | X | X | 0 |
| **FR6 分享图片** | 0 | X | X | X | 0 | X |

- **取数、排盘、呈现按结果向下游传递。** 已确认的日期参数进入排盘会话（`A21`），呈现读取计算结果（`A32`）。普通显示过滤直接更改 `Display`。位星开关会改计算输入并触发重算，已计入 DP2 的范围。[日期应用](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/session/mod.rs#L81)、[盘面绘制绑定](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/workspace/view/chart_workspace.rs#L115)、[两类显示开关](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/session/mod.rs#L245)
- **标注位置和图片由同一盘面基准派生。** 标注层和盘面共用局部坐标与缩放（`A43`）。图片从当前命盘、显示及配色和当前组的可见标注构建（`A62`、`A63`、`A64`），发起后使用冻结的内容绘制。[标注手势](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/workspace/view/chart_workspace.rs#L202)、[共同缩放](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/workspace/view/chart_workspace.rs#L324)、[图片快照](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/workspace/mod.rs#L312)
- **草稿保存与恢复形成双向作用。** 保存读取生效的 `Input` 和飞宫、显示配置和配色、全部标注及批注（`A52`、`A53`、`A54`）。打开后，恢复策略将草稿的这些值写回当前工作区，重新建立可见命盘与可编辑标注（`A25`、`A35`、`A45`）。例如，变更排盘参数会改写下一次保存的内容，打开另一份合法草稿又会改掉当前命盘。这两条都是该入口的实际功能。[草稿快照字段](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/workspace/snapshot.rs#L105)、[校验后重建会话](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/workspace/snapshot.rs#L63)、[安装草稿到工作区](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/workspace/mod.rs#L531)

**为什么换顺序也不行。** 排盘与草稿对应的 `A25` 和 `A52` 都非零。保持 FR/DP 配对时，把排盘放前面，恢复写入落在对角线上方。把草稿放前面，保存读取落在对角线上方。即使允许分别排列行和列，一个对角非零的下三角矩阵首行也必须恰好有一个 `X`。唯一候选是 FR1 与 DP1。移除这一行一列后，剩下各行仍至少有两个 `X`，无法得到下一行。[Suh 与 Do，Design Matrix Interpretation and Manipulation](https://patents.google.com/patent/US7546577B2/en)

**为什么单次工作流可以是下三角。** 以已打开的工作区为起点，只涉及取数、排盘、呈现、标注、图片五项时，取上述矩阵的 `1、2、3、4、6` 行和列，对角线上方全为 `0`。这是在已提交编辑的条件下得到的结果。把临时编辑也纳入分析时，图片入口本身会提交文字，导出还结束颜色编辑，因而会对在编状态产生额外作用。[导出和复制入口](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/workspace/mod.rs#L323)

### 下钻 · 同一个命宫的两种输入

若把「用月份和时辰决定当前命宫」与「直接指定当前命宫」当成两条应独立保持的 FR，二者构成满 `X` 的 `2×2` 子矩阵。

|  | 月份和时辰的联动策略 | 直接指定命宫的联动策略 |
| --- | :---: | :---: |
| 月时决定的命宫作为当前结果 | X | X |
| 手动指定的命宫作为当前结果 | X | X |

直接指定命宫会清空月、时。再把月、时都选上，就会用推算结果覆盖当前命宫。只填一项时，保留当前命宫。这两种方式在产品里表达的是同一条需求，即以用户选择的来源确定当前命宫。命宫变化后，大限跟随默认值，是这个结果继续向下游生效。[月时联动与手动指定](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/session/mod.rs#L229)、[月时齐全才更新](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/session/mod.rs#L283)、[大限跟随](https://github.com/matharts/zhiji/blob/ffead35b29a84b6d55fc48273b3834850624fd5c/src/session/mod.rs#L51)

## 公理二 · 最小化信息量

信息量由满足已设定功能要求的成功概率决定，`I = −log₂(p)`。目前材料能确认需求、状态读写和部分验收条件，缺少可比较设计在相同条件下的成功概率。这里能判定矩阵结构，信息量尚无法量化。例如，比较两种草稿方案时，可以先约定「合法草稿保存后恢复等价状态」「无效草稿保留当前工作」的判定条件，再给出场景分布和实测成功率。[Suh，MIT 2.882，第 1 章 §1.7.8](https://web.mit.edu/2.882/www/chapter1/chapter1.htm)

## 重构后的设计矩阵

读取结果是已校验的文档内容以及原始文件身份。未保存保护通过后，工作区用这些数据重建排盘会话并一次性安装显示、配色和标注。应用层随后用实际安装的内容建立干净基线。保存和导图各自以冻结快照为输入，发起操作前结束临时编辑的职责仍在工作区。[文件读取](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/draft/file.rs#L179)、[工作区恢复](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/workspace/mod.rs#L532)、[打开结果提交](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/files.rs#L319)

固定 `.ziwei` v4 格式与领域校验规则，在临时编辑已提交的条件下，按这一层的结果建模。草稿续编依次经过读取校验、排盘及显示和标注恢复。文件写入作为独立的下游能力。

| 功能需求 | 日期取数 | 读取校验 | 排盘会话 | 盘面呈现 | 标注分组 | 草稿写入 | 图片输出 |
| --- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| 取得日期排盘参数 | X | 0 | 0 | 0 | 0 | 0 | 0 |
| 从文件取得有效草稿内容 | 0 | X | 0 | 0 | 0 | 0 | 0 |
| 建立或恢复当前命盘 | X | X | X | 0 | 0 | 0 | 0 |
| 按选择查看盘面及恢复草稿显示 | 0 | X | X | X | 0 | 0 | 0 |
| 编辑、查看或恢复盘面标注 | 0 | X | 0 | X | X | 0 | 0 |
| 保存完整草稿 | 0 | 0 | X | X | X | X | 0 |
| 输出当前盘面图片 | 0 | 0 | X | X | X | 0 | X |

这组 FR 与 DP 的矩阵是下三角。读取和写入共同遵守格式契约，将来变更格式时需同时核对两侧。文件冲突、未保存确认和临时编辑提交仍由应用协调。

## 扩展到桌面应用

下面把上节固定的偏好、文件入口和生命周期纳入分析。FR1–FR7 沿用上节。新增 FR 的编号和 DP 配对固定，后续矩阵只列出参与同一问题的行和列。任一双向影响足以判定含有这对 FR/DP 的完整模型无法通过成对重排变成下三角。依据是本文分析时的工作树，包含前一节的草稿重构。

| 功能需求 | 主要设计参数 | 验收行为与依据 |
| --- | --- | --- |
| **FR8 调整当前应用行为。** | **DP8 设置动作与分发。** 用 `PreferenceChange` 将选项交给对应功能的状态所有者。 | 外观、用字、字号、动效、历法、导出倍率和自动检查在各自入口生效。恢复默认时保留自动更新选择。[设置动作](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/state.rs#L154)、[默认值入口](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/state.rs#L190)、[字段路由](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/state.rs#L211) |
| **FR9 保存和恢复跨启动偏好。** | **DP9 配置快照、恢复策略和串行写入。** 将当前配置写入 `settings.json`，加载时应用选项，按开关恢复显示与布局。 | 下次启动沿用保存值。配置损坏时保留原文件，用户可修复后重读或备份后保存。[应用偏好](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/state.rs#L313)、[保存快照](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/state.rs#L344)、[重读与恢复](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/preferences.rs#L32) |
| **FR10 从系统打开草稿或唤回应用。** | **DP10 系统入口与文件队列。** 平台事件交给活动工作区，按路径去重并排队处理。 | 已打开文件的重复请求唤回原会话。其他文件在批准替换后打开。排队期间当前保存可以完成。[系统打开及唤回](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/files.rs#L58)、[队列处理](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/files.rs#L121) |
| **FR11 安全结束当前工作。** | **DP11 未保存决策和关闭协调。** 普通退出、关闭窗口、替换文档和更新重启复用所需的保护与收尾。 | 可保存、放弃或取消。保存失败或期间产生新编辑时保护当前内容。macOS 关闭窗口可保留会话，其他平台关闭窗口进入退出流程。[文件意图](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/files.rs#L181)、[关闭复核](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/lifecycle.rs#L72)、[窗口关闭](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/lifecycle.rs#L276) |
| **FR12 获取适用于当前安装渠道的更新包。** | **DP12 检查、下载及签名验证。** 手动或自动获取候选，输出已验证的包。 | 检查、下载可取消；手动检查独立于自动开关；不支持应用内安装的渠道显示限制。[更新检查](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/updates/mod.rs#L197)、[下载与取消](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/updates/mod.rs#L222)、[发布和安装约束](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/interface.md#系统菜单与窗口生命周期) |
| **FR13 按用户确认安装更新并重启。** | **DP13 重启意图和平台安装器。** 请求关闭批准，安装器返回成功或失败。 | 就绪可延后，普通退出不会安装。设置保存失败阻止安装，安装失败恢复到工作区。[安装入口](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/updates/mod.rs#L366)、[安装结果处理](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/lifecycle.rs#L174)、[关闭后的安装分支](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/lifecycle.rs#L237) |
| **FR14 用键盘和辅助技术操作。** | **DP14 控件语义、焦点和窗口快捷键路由。** | 弹层处理自身按键，禁用命令无法从快捷键绕过，可访问名称和焦点有对应反馈。[快捷键处理](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/keyboard.rs#L7)、[无障碍规范](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/interface.md#键盘与无障碍) |
| **FR15 离线查阅帮助和平台快捷键。** | **DP15 内嵌指南与帮助面板。** | 离线显示指南和当前平台按键，关闭后焦点返回入口。[帮助内容与入口](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/help.rs#L9)、[帮助面板](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/interface.md#系统菜单与窗口生命周期) |
| **FR16 查看环境信息并发起反馈。** | **DP16 应用信息、剪贴板入口和预填反馈链接。** | 可复制版本、系统和架构，浏览器打开已预填环境的新建问题页，由用户提交。[反馈链接](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/links.rs#L20)、[复制入口](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/state.rs#L51) |
| **FR17 查找本地诊断记录。** | **DP17 脱敏日志及目录服务。** | 保留轮换日志，可打开目录或复制路径，目录打开失败可见。[默认诊断](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/diagnostics.rs#L105)、[后台打开](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/diagnostics.rs#L210)、[诊断文案与范围](../../docs/user-guide.md#设置与退出) |
| **FR18 播放、跳过或重播开场。** | **DP18 首次完成标记、动画时间轴和模态层。** | 符合条件的首次运行播放，支持跳过。重播保留工作区与既有标记。减少动效时直接进入工作区。[首次启动及完成标记](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/launch/mod.rs#L42)、[动效判断](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/launch/mod.rs#L104)、[重播绑定](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/state.rs#L114) |

### 盘面配色与全局偏好

| 功能需求 | DP4 当前盘面呈现与配色 | DP9 配置保存与恢复 |
| --- | :---: | :---: |
| FR4 按选择查看当前盘面并恢复草稿显示 | X | **X** |
| FR9 保存和恢复跨启动偏好 | X | X |

- **`A4,9`。** 应用偏好会直接写入活动 `Session` 的配色。开启显示记忆时还恢复保存的显示开关，关闭时应用默认开关。这里取 FR4 的盘面配色及显示结果，排盘计算保持独立。[应用偏好](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/state.rs#L313)、[设置会话配色](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/workspace/mod.rs#L273)、[纯显示与配色写入](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/session/mod.rs#L138)
- **`A9,4`。** 设置快照从当前 `Session` 读取配色。草稿恢复也会替换同一个值。假设 `settings.json` 可正常写入，打开配色与先前已提交值不同的草稿后，只要设置轮询发现颜色编辑器已关闭、配色发生变化，就会自动提交偏好写入。显示选项也会在形成偏好快照时一并记录。仅修改显示开关不会触发这条配色自动写入条件。[恢复草稿](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/workspace/mod.rs#L531)、[设置快照字段](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/state.rs#L344)、[配色自动写入判定](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/state.rs#L673)

在 macOS 上，用临时应用包、独立配置目录和合成 v4 草稿验证了写入链路。通过 LaunchServices 打开草稿后，应用仍在运行时，`settings.json` 中第一项颜色从 `[21, 43, 65]` 变为草稿中的 `[71, 82, 93]`，草稿文件字节一致。下次启动会应用新的全局值，由启动代码确定。若把「全局默认配色」和「当前草稿配色」定义为应彼此独立的结果，那么两者各自需要明确的写入来源。显示记忆的继承范围也需要单独明确。[启动加载偏好](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/state.rs#L280)、[应用偏好](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/state.rs#L313)

这组矩阵四格全为 `X`。交换顺序仍然有对角线上方的非零项。上一节的 7×7 将偏好固定，所以它仍可为下三角。

### 设置、退出与安装更新

FR12 的输出是在安装开始前取得已验签包。FR11 同时观察关闭批准和最后的窗口或进程状态。

| 功能需求 | DP9 配置保存与恢复 | DP12 检查与下载 | DP11 关闭协调 | DP13 重启安装 |
| --- | :---: | :---: | :---: | :---: |
| FR9 保存和恢复跨启动偏好 | X | 0 | **X** | 0 |
| FR12 获得已验证的更新包 | X | X | 0 | 0 |
| FR11 安全结束当前工作 | X | 0 | X | **X** |
| FR13 经用户确认完成更新安装与重启 | 0 | X | X | X |

- **偏好和关闭双向影响。** 关闭收尾主动捕获并保存最新偏好和布局（`A9,11`），保存结果又决定能否完成关闭（`A11,9`）。普通退出遇到设置故障可以等待用户明确放弃；更新重启遇到设置故障则拒绝开始安装。[关闭发起设置保存](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/lifecycle.rs#L310)、[布局快照](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/state.rs#L344)、[设置故障决策](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/lifecycle.rs#L72)
- **关闭和安装也有双向作用。** 安装需要关闭协调器通过未保存保护、收尾和复核（`A13,11`）。安装开始后，关闭命令被拦截，安装结果又决定退出旧进程还是恢复窗口（`A11,13`）。下载供给已验证的包（`A13,12`），自动检查开关影响下载流程（`A12,9`）。各项串过中间接口的影响只记在直接接口处。[更新设置路由](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/state.rs#L211)、[下载与安装交接](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/updates/mod.rs#L366)、[安装结果处理](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/lifecycle.rs#L174)、[安装期间关闭处理](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/lifecycle.rs#L276)

在把「当前工作安全收尾」「安装后的旧进程退出」一起计入 FR11 时，这个 `4×4` 矩阵每行至少有两个 `X`，因此任意行列重排都找不到只有一个 `X` 的首行。若只分析预安装阶段，可把「保存当前设置」「得到关闭批准」「执行安装」作为依次产生结果的独立阶段。这样得到的顺序适用于预安装切面，整个退出及更新交互仍包含等待、取消和恢复窗口。

系统打开也会与关闭协调交互。新外部打开会撤销未完成的退出意图；关闭或文件确认在进行时，队列又会等待，退出过程中迟到的打开结果会被丢弃。这在同一活动窗口中体现为 FR10 和 FR11 的双向作用。键盘、帮助和开场通过共用模态优先级接入同一层。诊断写入则消费各功能的失败摘要。[外部打开取消退出](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/files.rs#L58)、[等待条件](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/files.rs#L121)、[退出时处理打开结果](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/files.rs#L336)、[模态优先级](https://github.com/matharts/zhiji/blob/247e4f7f4f45d838d08603e597155ab5677b90a1/src/app/keyboard.rs#L7)、[后台诊断](https://github.com/matharts/zhiji/blob/cf8fde670300550048e459fc5fff9ee4b8ee85aa/docs/architecture.md#后台任务与关闭)

**扩展结论。** 把跨启动偏好、系统打开、关闭与更新纳入后，当前 FR/DP 划分下的完整模型包含双向耦合，矩阵无法通过成对重排成为下三角。除配色的 macOS 原生探针外，七项现有定向测试通过，覆盖配色编辑持久化、显示记忆、外部打开对退出的影响、更新取消及设置保存失败、开场重播和诊断。现有验证足以检查这些具体行为，缺少用于计算第二公理信息量的可比成功率。
