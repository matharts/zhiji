# 构建与发布

从目标提交的干净检出生成正式包。保存 Git 提交、CI 运行、包校验值和目标系统验收记录。[发布里程碑](https://github.com/matharts/zhiji/issues/9)

## 本地打包

```sh
mise exec -- cargo build --locked --release -p zhiji
mise exec -- cargo packager --release --formats app         # macOS
mise exec -- cargo packager --release --formats nsis        # Windows
mise exec -- cargo packager --release --formats appimage,deb # Linux
```

Linux 使用 [Desktop 工作流](../.github/workflows/desktop.yml) 中已校验的 AppRun。macOS 正式分发需配置 Developer ID 签名与公证。上传的 CI 产物须经发布者审阅后公开。

## 发布检查

在三平台的真实安装包上检查安装、启动、草稿双击与保存、盘面复制或导出、卸载及系统默认文件关联。Linux 检查 MIME 缓存更新。公开更新源可用后，用发布过的客户端完成一次真正升级，并检查草稿与设置保持、取消和失败恢复。

[第三方许可证](README.md#专项参考) · [Rune 补丁许可证](../packaging/licenses/rune-patches/README.md) · [测试与实机验收](testing.md)

## 签名更新

首次配置使用 `mise exec -- node tools/release/updates.ts keygen`。保护已有私钥，轮换公钥前确认已发布客户端仍可验证过渡版本。自动化使用 GitHub Secret `CARGO_PACKAGER_SIGN_PRIVATE_KEY` 及可选密码。

在 `main` 手动运行 [Desktop 工作流](https://github.com/matharts/zhiji/actions/workflows/desktop.yml) 的 `verify_update_signing` 演练完整签名和客户端验签。正式版本使用与 Cargo 版本一致的正式标签，聚合四个构建目标的更新清单、包和签名，再发布同一次 Release。

打标签前，将面向用户的更新说明写入 `packaging/updates/notes/<版本号>.txt`。用户可在「设置 → 关于」阅读，GitHub 发布页也以此为唯一正文来源。[历史示例](../packaging/updates/notes/0.2.0.txt)

## GitHub 发布日志

正式版本标签统一使用 `vX.Y.Z`（与 `Cargo.toml` 一致），GitHub Release 标题使用 `知几 vX.Y.Z`。正文直接来自 `packaging/updates/notes/<版本号>.txt`，参照 Zed / SiYuan 等桌面应用的克制写法：**不重复大标题、不堆表格/折叠块/警告框、不重复 GitHub 自带的下载附件列表**。

### 结构与顺序

1. **可选导语**：1–2 句平实概括这一版最值得关注的变化（小补丁版可省略）。
2. `## 升级注意`：仅在涉及旧草稿兼容、数据迁移或回退限制时置于最前，常规版本不写。
3. `## 新增`、`## 改进`、`## 修复`：仅保留有内容的分组；某组条目较多（如 4 条以上）时，可用 `### 功能域` 细分。
4. **条目写法**：用 `- ` 引出完整、简洁、面向用户的单行句子（统一句号结尾）；确需补充操作路径时，另起一行并缩进两个空格。
5. 不在 `notes/<版本号>.txt` 中写 `# ` 一级标题、`## 安装` / `## Install`、下载表格或固定签名提示，避免挤占应用内 4 KiB 清单预算（`0.2.0.txt` 及更早版本保持历史原样）。

### 面向用户的写作口径

只回答用户的一个问题：**更新之后，对我用起来有什么变化？** 不写内部重构、静态检查、CI 迁移、常规依赖升级，也不把实现术语直接写给用户：

| 避免（研发/实现视角） | 推荐（用户视角） |
| --- | --- |
| 「设置 → 关于」与自动更新共用弹窗 | 在「设置 → 关于」检查更新或收到提示时，可以直接在弹窗里阅读新版本改动。 |
| 减少笔画较多时选取、拖动标注的重复计算 | 笔画较多时，选中和拖动标注更流畅。 |
| 覆盖保存前再次检查磁盘文件 | 如果草稿在别处被修改过，保存前会先提醒确认，避免误覆盖。 |
| 海外城市支持按列表中文名搜索 | 海外城市可以直接用中文名搜索，重名地点会显示经度方便区分。 |

```text
这一版让更新前就能直接看清改动内容，并改进了来因宫印章配色、海外城市搜索和盘边批注体验。

## 新增

- 在「设置 → 关于」检查更新或收到提示时，可以直接在弹窗里阅读新版本改动。
- 来因宫印章新增六套传统色并支持自定底色，复制或导出命盘时会保留当前选择。

## 改进

### 批注与草稿

- 笔画较多时，选中和拖动标注更流畅。
- 如果草稿在别处被修改过，保存前会先提醒确认，避免误覆盖。

### 出生时间与地点

- 海外城市可以直接用中文名搜索，重名地点会显示经度方便区分。

## 修复

- 缩放并移动标注到盘边后，草稿现在可以正常保存。
```

### 校验与生成

发布前用 [notes.ts](../tools/release/notes.ts) 校验说明并附加极简的 `## 安装`（仅指向官网下载页，以及在启用 `--unsigned-macos` 时追加一句未公证提示）：

```sh
mise exec -- node tools/release/notes.ts check <版本号>
mise exec -- node tools/release/notes.ts render <版本号> --unsigned-macos --out target/release-notes.md
```

省略 `<版本号>` 时默认读取 `Cargo.toml` 的 `version`。生成的 Markdown 可直接传给 `gh release create v<版本号> --title "知几 v<版本号>" --notes-file target/release-notes.md`。如需附带对比链接，传入 `--prev <上一标签>`（默认自动查找小于当前版本的最近 `vX.Y.Z` 标签）。

[更新协议与密钥](../packaging/updates/README.md) · [签名工具](../tools/release/updates.ts)

### 国内更新镜像

GitHub 正式 Release 资产齐全后，在 `main` 手动运行 [Website 工作流](https://github.com/matharts/zhiji/actions/workflows/website.yml) 的 `mirror_latest_updates`。发布后从国内网络检查镜像可达、包可验签且旧版客户端能完成升级。

## 官网部署

部署流程由 [Website 工作流](../.github/workflows/website.yml) 执行。设置腾讯云 COS 静态索引、官网 HTTPS 和对象公开读取权限。GitHub 的 `website-production` 环境只开放 `main`，用专用的 `TENCENT_SECRET_ID` 和 `TENCENT_SECRET_KEY` 授予工作流所需的对象上传权限。部署后，工作流将公开路由、别名和构建产物中的脚本、样式和字体逐一与本次构建核对，并在失败时报告具体路径。

推送到 `main` 时，Website 用与仓库检查相同的路径判定选择是否构建和部署。PR 复用 Website 验证，生产发布和手动镜像由 Website 直接运行，并使用 `website-production` 的环境凭证。

[静态网站配置](https://cloud.tencent.com/document/product/436/32670) · [自定义源站域名](https://cloud.tencent.com/document/product/436/36638) · [CAM 用户策略](https://cloud.tencent.com/document/product/436/68280)

## 草稿兼容与诊断

现场反馈可在「设置 → 关于」打开诊断日志。默认日志只记录结构化事件、失败阶段和错误类别；显式指定 `ZHIJI_DIAGNOSTICS` 后保存的详细日志仍可能含私人信息，分享前应检查。

[草稿样例](../tests/fixtures/draft/README.md) · [使用帮助](user-guide.md)
