# 发布到 OpenIDEA 社区插件市场

维护者为 [chenhai8](https://github.com/chenhai8)，插件 ID 固定为 `chenhai8.open-apifox-sync`。本机只需要 Git Bash 和浏览器。Rust、官方打包工具、校验和签名均在 GitHub Actions 中执行。

## 1. 首次配置签名

先在[官方注册库](https://github.com/l0ng-ai/openidea-plugins/tree/main/publishers)确认 `chenhai8` 没有被其他发布者占用。首次发布前确认你有权按 MIT 许可证公开仓库代码。

在 Windows Git Bash 中运行以下命令。只需要生成一次。文件保存在用户主目录，已有文件会阻止覆盖。OpenIDEA 0.1.60 的 [签名实现](https://github.com/l0ng-ai/openidea/blob/v0.1.60/crates/ide-extension/src/package.rs) 使用标准 Base64 编码的 32 字节随机种子，以下命令生成同一格式。

```bash
(umask 077; set -C; openssl rand -base64 32 > "$HOME/chenhai8-openidea.key")
```

请将私钥安全备份到加密的密码管理器，避免保存在共享目录。不要上传私钥文件、截图或发送给他人。如果已经有发布密钥，请沿用原密钥。

打开 [Actions Secrets](https://github.com/chenhai8/open-apifox-sync/settings/secrets/actions) → **New repository secret**，Name 填 `OPENIDEA_SIGNING_KEY`。用下面的命令复制密钥，在 Secret 输入框粘贴，点击 **Add secret**，随后清理剪贴板及其历史。请勿将 Apifox 访问令牌用于发布。

```bash
clip.exe < "$HOME/chenhai8-openidea.key"
```

## 2. 先推送 main 并验证

在插件仓库检查改动。首次提交需包含 `src/scope.rs` 和旧版 `settings.json` 的删除记录。确认变更中没有内部数据、真实令牌、私钥和 SDK 参考目录。

```bash
cd /g/otherProject/open-apifox-sync
git status --short
git add -- .github/workflows/build.yml .gitignore Cargo.toml plugin.toml LICENSE icon.svg README.md PUBLISHING.md src/config.rs src/lib.rs src/scope.rs src/tests.rs web/index.html
git add -u -- settings.json
git diff --cached --check
git diff --cached --stat
```

若已经提交过旧版设置文件删除记录，跳过 `git add -u -- settings.json`。检查后执行以下命令。

```bash
git commit -m "Prepare open-apifox-sync 1.0.0 for OpenIDEA Marketplace"
git push origin main
```

在 [Actions](https://github.com/chenhai8/open-apifox-sync/actions) 查看 main 构建。下载 **open-apifox-sync**，解压后在 OpenIDEA 中安装开发包。在不暴露公司数据的测试项目里验证令牌、映射、预览、取消和上传。此时 release 任务跳过属于正常现象。

## 3. 发布签名版本

确认测试通过且当前提交就是通过验证的 main。标签必须与 plugin.toml 和 Cargo.toml 的版本一致。

```bash
git tag -a v1.0.0 -m "OpenIDEA plugin 1.0.0"
git push origin v1.0.0
```

打开标签对应的 Actions 运行，确认 **plugin** 和 **release** 均成功。[Releases](https://github.com/chenhai8/open-apifox-sync/releases) 应包含签名包和 SHA256SUMS。运行摘要会显示注册文件，也可下载 **marketplace-registration** 解压查看。若因缺少 Secret 失败，补好 Secret 后在原标签运行页面选择 Re-run failed jobs。已公开的版本请勿覆盖。

## 4. 提交官方注册 PR

1. 在 [openidea-plugins](https://github.com/l0ng-ai/openidea-plugins) 点击 **Fork**，选择自己的账号，保留仓库名。已有 Fork 时先 Sync fork。
2. 在自己的 Fork 创建分支 `list-open-apifox-sync-1.0.0`。选择 **Add file → Create new file**，按 Actions 摘要中的路径和内容逐个创建以下文件，提交在同一个分支。仅复制代码块里的 TOML 正文。
   - `publishers/chenhai8.toml` 包含 GitHub 账号及公钥，首次注册使用。
   - `plugins/chenhai8.open-apifox-sync.toml` 包含仓库、推荐条件、版本、安装包地址和摘要。
3. 点击 **Contribute → Open pull request**。确认目标是 `l0ng-ai/openidea-plugins:main`，Files changed 只有这两个文件。标题可用 `List chenhai8.open-apifox-sync 1.0.0`。正文可使用下方说明。
4. 等待 CI 检查和维护者审核。合并后给市场索引预留约一小时，再到 Settings → Plugins → Available 搜索。若搜不到，检查 IDE 版本是否兼容、是否启用默认市场。

> This plugin previews Spring controller endpoints locally and uploads selected OpenAPI documentation to Apifox after confirmation. It reads the current editor and related project sources, uses Git remote identity for local mapping scope, stores mappings locally and uses IDE Secrets for authentication. Network access is limited to api.apifox.com. Source, permission details and build workflow are available at https://github.com/chenhai8/open-apifox-sync.

## 5. 后续版本

同步提高 Cargo.toml、plugin.toml 的版本并更新 change-notes。完成 main 验证后推送对应的新标签。继续使用原签名密钥。在注册库自己的新分支中，只向已有插件文件追加本次生成的 `[[versions]]` 段，保留原有版本和发布者信息，再提交更新 PR。若公钥意外变化，请先排查密钥，按[官方换钥流程](https://github.com/l0ng-ai/openidea-plugins#rules)处理。

市场审核合并后，用户可在 OpenIDEA 中执行 **Update All Plugins**。旧版无发布者前缀的本地包需要先停用，切换到新 ID 后重新配置。开发包与签名包同版本时，请先停用开发包并通过安装包菜单安装签名版，避免误以为已收到市场更新。
