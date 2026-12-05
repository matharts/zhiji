# 开发工具

从仓库根目录运行。

```sh
mise exec -- node tools/verify.ts --help
mise exec -- node tools/birthplaces/rebuild-catalog.ts
mise exec -- node tools/birthplaces/audit-names.ts
```

需隔离重建时，设置 `ZHIJI_PLACES_ROOT` 指向含 `assets/` 与 `tools/birthplaces/sources/` 的临时目录。审阅实际地点数据和清单的改动。

[固定地点来源](birthplaces/sources/README.md) · [字体来源](../assets/fonts/README.md) · [离线历法验证](calendar-validation/README.md) · [签名与发布](../docs/releasing.md)
