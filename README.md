<h1 align="center">
  <img src="docs/images/readme/app-icon.png" width="44" height="44" align="absmiddle" alt=""> 知几 · Zhiji
</h1>

<p align="center">
  <strong>开源的紫微斗数桌面应用</strong><br>
  排盘、看飞化，保存可编辑的命例。
</p>

<p align="center">
  <a href="https://zhiji.0x219.com/download/#platform-macos">
    <picture>
      <source media="(max-width: 690px) and (prefers-color-scheme: dark)" srcset="docs/images/readme/download-macos-compact-dark.png">
      <source media="(max-width: 690px)" srcset="docs/images/readme/download-macos-compact.png">
      <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/download-macos-dark.png">
      <img src="docs/images/readme/download-macos.png" height="52" alt="下载 macOS 公开测试版（Apple 芯片或 Intel）">
    </picture>
  </a>
  <a href="https://zhiji.0x219.com/download/#platform-windows">
    <picture>
      <source media="(max-width: 690px) and (prefers-color-scheme: dark)" srcset="docs/images/readme/download-windows-compact-dark.png">
      <source media="(max-width: 690px)" srcset="docs/images/readme/download-windows-compact.png">
      <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/download-windows-dark.png">
      <img src="docs/images/readme/download-windows.png" height="52" alt="下载 Windows 公开测试版（x64 安装程序）">
    </picture>
  </a>
  <a href="https://zhiji.0x219.com/download/#platform-linux">
    <picture>
      <source media="(max-width: 690px) and (prefers-color-scheme: dark)" srcset="docs/images/readme/download-linux-compact-dark.png">
      <source media="(max-width: 690px)" srcset="docs/images/readme/download-linux-compact.png">
      <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/download-linux-dark.png">
      <img src="docs/images/readme/download-linux.png" height="52" alt="下载 Linux 公开测试版（AppImage 或 DEB）">
    </picture>
  </a>
</p>

<p align="center">
  <a href="https://zhiji.0x219.com/">官网</a> ·
  <a href="#功能">功能</a> ·
  <a href="docs/user-guide.md">使用帮助</a>
</p>

<p align="center">
  <picture>
    <source media="(max-width: 560px) and (prefers-color-scheme: dark)" srcset="docs/images/readme/workspace-narrow-dark.webp">
    <source media="(max-width: 560px)" srcset="docs/images/readme/workspace-narrow.webp">
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/workspace-dark.webp">
    <img src="docs/images/readme/workspace.webp" width="100%" alt="知几的甲子年参考盘。选中命宫后，盘面高亮禄、权、科、忌所落的星曜。">
  </picture><br>
  <sub>甲子年参考盘 · 命宫化禄落在子女宫的天同</sub>
</p>

> [!NOTE]
> 知几正在**公开测试**。公测期间可能新增、移除或大幅调整多项功能，操作方式也可能随之变化。

## 为什么是知几

我做知几，是想让自己和同行在教学、学习和写文章时，有一款用得顺手的紫微斗数工具。设计从专业命理师平时怎么看盘、怎么讲盘、怎么记下判断出发。

讲课时，点宫位讲四化，直接在盘上圈出正在讲的位置。自己学习时，把当时的判断和标注存进命例，隔一段时间再从书签回看。写文章时，导出带标注的盘面，放在相应的讲解旁。

## 功能

### 起盘

<p align="center">
  <picture>
    <source media="(max-width: 560px) and (prefers-color-scheme: dark)" srcset="docs/images/readme/date-narrow-dark.webp">
    <source media="(max-width: 560px)" srcset="docs/images/readme/date-narrow.webp">
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/date-dark.webp">
    <img src="docs/images/readme/date.webp" width="100%" alt="知几的日期取数面板，可在公历、农历、干支反推之间切换。">
  </picture>
</p>

已有排盘参数时，可以直接在右侧面板填写。手上是出生日期或四柱时，可以用**日期取数**。

- **公历** 选择钟表上的出生日期和时间，出生地可选填。
- **农历** 直接选择农历年月日和时辰，支持闰月。
- **干支反推** 按年月日时四柱搜索候选时间，从结果中选定一个时间区间。

取数确认后，排盘参数会回填到侧栏，仍可手动调整。**紫占**还可以随机起盘，或按设备当前的本地时间起盘。

#### 排盘规则

- **公历校时** 出生地留空时按固定北京时间（UTC+8）取数。填写出生地后，按当地时区确定时刻，再换算为真太阳时。
- **闰月** 初一到十五按该月排，十六起按下一个月排。例如闰六月十六，排盘月份用七月，农历日仍为十六。
- **晚子时生日** 公历取数和干支反推回填时，23:00–23:59 可按当天或次日取排盘生日，默认当天。公历填写出生地后，以校时后的时刻判断晚子时。直接选择农历时，以所选生日为准。
- **四柱日柱换日** 干支反推时可选择 0 点或 23 点换日柱，默认 0 点。

两项换日规则都可在「设置 → 排盘」中调整。

### 看盘

<p align="center">
  <picture>
    <source media="(max-width: 560px) and (prefers-color-scheme: dark)" srcset="docs/images/readme/chart-study-narrow-dark.webp">
    <source media="(max-width: 560px)" srcset="docs/images/readme/chart-study-narrow.webp">
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/chart-study-dark.webp">
    <img src="docs/images/readme/chart-study.webp" width="100%" alt="知几的显示设置。示例选中化忌和向心，盘面显示对应的自化连线。">
  </picture>
</p>

十二宫和星曜排在同一张盘上，可切换**大限与流年**，也可以把指定宫位设为大命。点选一个宫位，盘面会高亮禄、权、科、忌所落的星曜。

侧栏可分别筛选**生年四化**和**自化**，也可按向心或离心查看自化。宫干、宫支、宫职等显示项可以单独开关。

### 留稿

<p align="center">
  <picture>
    <source media="(max-width: 560px) and (prefers-color-scheme: dark)" srcset="docs/images/readme/notes-narrow-dark.webp">
    <source media="(max-width: 560px)" srcset="docs/images/readme/notes-narrow.webp">
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/notes-dark.webp">
    <img src="docs/images/readme/notes.webp" width="100%" alt="知几的命例批注界面，示例记录命宫化禄落在子女宫的天同。">
  </picture>
</p>

可以直接在命盘上圈画、画箭头或写字。每条批注可以记录一个主题和对应的判断。

鼠标移到书签上即可回看批注。点选书签后，新画的线条和文字会归到这条批注里，便于按主题整理同一张盘上的观察。

### 保存与分享

<p align="center">
  <picture>
    <source media="(max-width: 560px) and (prefers-color-scheme: dark)" srcset="docs/images/readme/save-share-narrow-dark.webp">
    <source media="(max-width: 560px)" srcset="docs/images/readme/save-share-narrow.webp">
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/save-share-dark.webp">
    <img src="docs/images/readme/save-share.webp" width="100%" alt="知几的更多操作菜单，可保存命例或复制图片。演示中导出的 PNG 保留了天同旁的紫色圈画。">
  </picture>
</p>

- **命例** `.ziwei` 是可继续编辑的本地文件，保存排盘参数、盘面显示设置、配色、批注、标注、元信息和可选的起盘来源记录。
- **图片** 支持导出 1×、2×、3× 的 PNG，也能直接复制 2× 盘面图片。分享时可以先调整盘面内容和标注的显示。

#### 本地数据与隐私

首次保存时由你选择命例位置。换电脑时，复制 `.ziwei` 文件，再在知几里选择「打开命例」。通过日期取数或紫占生成的命例会记录可选的起盘来源信息（公历、农历、干支反推或紫占的原始信息）；重新打开时仍以排盘参数还原盘面。

排盘、批注、保存和导出都在本机完成。检查或下载更新、打开 GitHub 反馈页需要联网。自动更新可在「设置 → 关于」中关闭。

应用内的「反馈问题」会预填版本、操作系统和运行架构，由你填写并提交。诊断日志保存在本机，也可从「设置 → 关于」打开日志目录。

### 工作区

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/workspace-settings-dark.webp">
    <img src="docs/images/readme/workspace-settings.webp" width="680" alt="知几的外观设置，展示浅色与深色、字号、简繁体、盘面配色，以及来因印章的六种传统色和自定义色。">
  </picture>
</p>

右侧面板可切换单列或双列，也可收起，为命盘留出更多空间。日间和夜晚外观、界面字号和盘面配色都可调整，界面与命盘可以分别选择简体或繁体。

新建命例、保存、导出图片和撤销标注都可以用快捷键。应用内置离线使用帮助与各平台的快捷键表。

## 下载与反馈

- **macOS** 提供 Apple 芯片（arm64）和 Intel（x86_64）两种 ZIP，解压后将「知几」移到「应用程序」。
- **Windows** 提供 x64 安装程序，下载后运行。
- **Linux** 公测包适用于 x86_64，要求 glibc 2.39 或更高版本。可运行 AppImage，或用系统包管理器安装 DEB。

[安装说明](https://zhiji.0x219.com/download/#installation) · [公测发布说明](https://github.com/matharts/zhiji/releases/tag/0.1.0-beta.1) · [所有发行版](https://github.com/matharts/zhiji/releases) · [反馈问题](https://github.com/matharts/zhiji/issues)

---

<p align="center">
  <sub>知几取意《周易·系辞下》的「知几其神乎！」</sub><br>
  <sub><a href="LICENSE">MIT 许可证</a> · <a href="docs/README.md#专项参考">第三方资源</a></sub>
</p>
