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

工作流以提交 SHA 固定外部 Actions，行末标出对应发布版本。Renovate 继续提出升级 PR。更新 Rune 时，将主依赖、同源 Cargo 补丁及成员依赖一起固定到同一提交，并更新锁文件。桌面架构检查会指出有差异的清单条目。

## 发布检查

在三平台的真实安装包上检查安装、启动、草稿双击与保存、盘面复制或导出、卸载及系统默认文件关联。Linux 检查 MIME 缓存更新。公开更新源可用后，用发布过的客户端完成一次真正升级，并检查草稿与设置保持、取消和失败恢复。

[第三方许可证](README.md#专项参考) · [Rune 补丁许可证](../packaging/licenses/rune-patches/README.md) · [测试与实机验收](testing.md)

## 签名更新

首次配置使用 `mise exec -- node tools/release/updates.ts keygen`。保护已有私钥，轮换公钥前确认已发布客户端仍可验证过渡版本。自动化使用 GitHub Secret `CARGO_PACKAGER_SIGN_PRIVATE_KEY` 及可选密码。

在 `main` 手动运行 [Desktop 工作流](https://github.com/matharts/zhiji/actions/workflows/desktop.yml) 的 `verify_update_signing` 演练完整签名和客户端验签。正式版本使用与 Cargo 版本一致的正式标签，聚合四个构建目标的更新清单、包和签名，再发布同一次 Release。

打标签前，将面向用户的更新说明写入 `packaging/updates/notes/<版本号>.txt`，例如 `packaging/updates/notes/0.2.0.txt`。使用 UTF-8 纯文本，总长度最多 4 KiB。打包时会把同版本的说明写入签名清单。应用在更新弹窗显示说明，用户也可以从「设置 → 关于」打开这个弹窗。GitHub 发布页可沿用这份说明。

少量改动可以逐行写。较长的说明用 `##` 分组、`-` 引出改动标题，需要补充时另起一行并缩进两个空格。应用按文件顺序显示说明，内容较长时可以在更新提醒内滚动阅读。

```text
## 新增
- 调整向心标记的位置
  在「设置 → 外观」选择箭尖旁或线身内。

## 修复
- 缩放命盘后仍可保存草稿
```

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
