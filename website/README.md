# 知几官网

在 `website/` 安装依赖并启动 Astro。

```sh
pnpm install --frozen-lockfile
pnpm dev
```

从仓库根目录运行与 CI 相同的两步检查。

```sh
mise exec -- node tools/verify.ts website
mise exec -- node tools/verify.ts website-browser
```

第一步运行单测、检查类型并构建官网。第二步使用 Chromium 检查刚构建的页面。依赖和 Chromium 已缓存时，两步都可加 `--offline`。

[官网 CI](../.github/workflows/website.yml) · [官网部署](../docs/releasing.md#官网部署)

部署时先上传资源和规范页面，再根据发布清单把目录页上传到对应的无斜杠 COS 对象键，例如以 `guide/index.html` 的内容写入 `guide`。这样直达 `/guide` 时能取得指南页。发布后探针对两种 URL 都核对 MIME 和页面内容。

## 下载与发布状态

公开或撤下测试版时更新 [发布配置](src/scripts/release.ts)。

## 标题字体

标题使用项目已有 Source Han Serif 衍生字体的站点文字子集，许可见 [`public/fonts/OFL-Source-Han-Serif.txt`](public/fonts/OFL-Source-Han-Serif.txt)。未覆盖的字符使用系统衬线字体回退。

“知几”使用同源的 `ZhijiChineseSerif-VF.otf` 提取字形，通过 `unicode-range` 补充到标题字体中，保留其他文字的现有字形。更新方式：

```sh
hb-subset ../assets/fonts/ZhijiChineseSerif-VF.otf --unicodes=U+51E0,U+77E5 --output-file=/tmp/zhiji-name.otf --name-IDs='*' --name-languages='*'
woff2_compress /tmp/zhiji-name.otf
cp /tmp/zhiji-name.woff2 public/fonts/zhiji-name.woff2
```
