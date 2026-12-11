# 三端签名更新

`public-key.txt` 是随二进制编译的 Minisign 公钥。macOS、Windows 和 Linux 共用 cargo-packager 的资产协议、该公钥以及同一套 Rust 更新状态机，不加载 Sparkle。

安装库采用 cargo-packager 项目的 MIT 许可，复用仓库中已有的许可文件并随包放入 `licenses/updater/`。

正式包格式分别为 `.app.tar.gz`、NSIS `.exe` 和 AppImage。Linux DEB 继续提供给系统包管理渠道，不尝试直接覆盖包管理器拥有的文件。发布时网站优先提供支持应用内更新的 AppImage。

发布资产由 `tools/release/updates.ts prepare <打包目录>` 生成。使用本次 `cargo packager` 的输出目录。macOS 签名前核对应用内的版本，Windows 和 Linux 按打包器生成的文件名核对版本与架构。

更新源为 `latest-<系统>-<架构>.json`，包含原始 `payload` 字符串及其签名。载荷绑定正式版本、目标架构、GitHub 资产 URL、字节数和资产签名。更新器先验证元数据签名，再解析并派生同一资产的国内镜像地址，下载后再验证资产签名。兼容清单可以省略字节数或填零；若服务器也未提供总大小，下载只显示阶段和网速。下载仍限制为 256 MiB 并验证完整资产签名。镜像与 GitHub 使用相同的签名字节。[发布约定](../../docs/releasing.md#国内更新镜像)。

私钥由 `tools/release/updates.ts keygen` 创建在仓库外的 `~/.config/zhiji-updater/updater.key`；macOS/Linux 设置文件权限 0600 和私钥目录权限 0700，Windows 依靠用户配置目录的 ACL，须确认其他普通用户不能读取。不得将私钥提交到仓库。CI 使用 `CARGO_PACKAGER_SIGN_PRIVATE_KEY` 和可选的 `CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD` secrets。轮换公钥需要先设计兼容过渡，不能直接替换已发布客户端的信任来源。

各正式版本的更新说明放在 `packaging/updates/notes/<版本>.txt`。构建工具会把最近的历史说明一起签入清单，客户端只展示跨过的版本。需要让紧急更新突破三天暂藏时，为该版本添加同目录的空文件 `<版本>.urgent`。用户永久关闭顶栏提示的设置优先。

发布清单也会记录当前版本以前最近的紧急版本（含只有 `.urgent` 标记的版本）。客户端用这项已签名信息判断三天隐藏期内是否有新的紧急修复。
