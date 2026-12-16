# open-apifox-sync

面向 OpenIDEA 0.1.60（插件 API 1.23）的 Rust / WASI 插件。编辑器右键可预览或上传当前 Spring 接口、当前 Controller。预览只读取本地源码，无需令牌或运行后端。

## 安装与更新

社区插件，由 chenhai8 维护，采用 [MIT 许可证](LICENSE)。市场收录后，在 Settings → Plugins → Available 搜索 **open-apifox-sync**，核对发布者 **chenhai8**。通过齿轮菜单的 Update All 更新。也可以从 [Releases](https://github.com/chenhai8/open-apifox-sync/releases) 下载签名的 `.oiplugin`，通过 Install Plugin from Package File… 安装。

从旧版升级时，先记录映射与覆盖策略，停用旧版，再安装新 ID `chenhai8.open-apifox-sync`，重新保存令牌与映射。旧版与新版的插件存储相互独立。发布者操作见[市场发布指南](PUBLISHING.md)。

## 权限与数据流

| 权限 | 用途 |
| --- | --- |
| `editor.read` | 读取当前编辑器内容和光标位置，识别待同步的方法 |
| `project.read` | 按需查找模块、Controller 及其依赖类型，读取 Git 工作目录指针 |
| `vcs.read` | 识别 Git 远端，使同仓库工作目录共享映射 |
| `storage` | 在本机保存项目映射、全局映射、范围选择及覆盖策略 |
| `secrets` | 由 OpenIDEA 保管令牌并为 Apifox 请求注入凭据 |
| `net:api.apifox.com` | 验证令牌、查询项目与目标列表、向所选目标导入 OpenAPI 文档 |

预览在本地完成。上传前请检查目标和文档，路径、字段、类型和源码注释可能包含内部信息。仅在确认上传后发送接口文档。请勿在 issue、截图、构建日志中提供真实令牌或公司数据。

## 从 GitHub 构建和安装

1. 将本目录内容放到仓库根目录，确保包含隐藏的 `.github/workflows/build.yml` 和 `.gitignore`。不要上传本地的 `.sdk-ref`，其中只有 SDK 参考资料和语法检查工具。
2. 推送后在 Actions 打开 Build open-apifox-sync，或在默认分支手动 Run workflow。工作流运行单元测试、编译 wasm32-wasip2，再用同版本官方 CLI 检查插件包。构建无需 Apifox 令牌。
3. 成功后下载 Artifacts 下的 **open-apifox-sync**。解压 GitHub 下载的 ZIP，取出 chenhai8.open-apifox-sync-1.0.0.oiplugin。另一个 build-lock 只含首次解析的 Cargo.lock，需要固定后续构建依赖时可将它提交到根目录。
4. 在 Settings → Plugins → 齿轮菜单 → Install Plugin from Package File… 选择解压得到的 .oiplugin 文件。检查未签名本地包的权限后启用。

## 先预览，再配置

在 src/main/java 下打开一个 Controller，光标放在方法体、声明或 Javadoc 内，右键 **Apifox · 接口同步 → 预览当前接口**。只读 JSON 页签中检查 paths 和 components.schemas。预览整类时检查所有路由。当前编辑器未保存的内容也会参与生成。

## 配置项目映射

关闭原生设置窗口后，在主窗口选择「工具 → Apifox · 配置项目映射」，也可在 Java 编辑器右键菜单「Apifox · 接口同步」 中打开。验证进度和结果直接显示在令牌输入框下方。测试已有令牌时留空令牌输入框即可。插件使用 storage 和 vcs.read 权限，在本机保存映射并识别仓库。

1. 在页首输入令牌并点击「保存并测试」。已有令牌可以留空。输入新令牌会先替换 Secrets 中的旧值，再请求当前用户的项目列表。验证不需要映射，不会导入或导出文档。
2. 仅在添加映射或首次聚焦代码模块时查找文件路径，同一配置窗口内复用结果。选择包含 src/main/java 下 *Controller.java 的候选模块（排除 feign 目录）。项目下拉框可直接按团队名、项目名称或 ID 搜索。选择目标项目后选择分支、模块和目录。编辑已有映射可点「刷新目标列表」。列表不可用时展开「手动填写目标 ID」，填好后点击「应用到当前行」。
3. 选择项目映射或全局映射和覆盖策略，点击「保存并使用当前映射」。只有当前选中的范围会被保存。切换账号后请重新核对映射。
   - 项目映射按 Git origin 的主机和路径识别仓库，只有一个其他远端时使用该远端。同一远端的 Worktree 和独立克隆共享映射。没有远端时尝试按标准 Worktree 的绝对 gitdir 指针识别主目录，其余情况按本地目录保存。
   - 全局映射只供主动选择它的仓库共用，修改会影响所有正在使用它的仓库。切回项目映射并保存可恢复该仓库独立配置。令牌由同一用户的插件 Secrets 共享。
   - 升级后首次从原工作目录打开配置，刷新目标列表核对名称并保存一次，让其他 Worktree 使用该映射。已指定的覆盖策略保留，原先继承 IDE 的设置改为只新增。确认框显示已保存名称，远端改名后请刷新并保存。
4. 列表接口采用 Apifox CLI 2.2.12 的请求方式，依赖服务端兼容性。列表读取成功不代表拥有上传权限。配置页不会自动上传任何接口。

也可以在 Settings → Plugins 中找到插件的 Secrets，填写 Apifox API 访问令牌。令牌由宿主保存并替换请求头占位符。请勿写入映射表、GitHub Secrets、源码或日志。只连接公网 api.apifox.com。

### 手动填写目标 ID

在项目映射对话框中添加映射，选择代码模块，展开「手动填写目标 ID」。下表为虚构示例，ID 需替换为 Apifox 中的实际数字 ID。

| 启用 | 代码模块 | 项目 ID | 分支 ID | 模块 ID | 接口目录 ID |
|---|---|---|---|---|---|
| 是 | produce/produce-biz | 123456 | 留空 | 789012 | 留空 |

- 代码模块从 Maven 模块列表选择，匹配多条会停止。
- 分支空白表示主分支，目录空白表示根目录。请实际留空，不输入“留空”。数据模型使用默认模型目录。项目和模块必填。
- 测试按钮会独立读取可访问项目数量，和映射启用状态无关。
- 保存映射后关闭配置页，在 Controller 方法内右键 → Apifox · 接口同步 → 上传当前接口到 Apifox。整类同步请选择「上传当前 Controller 到 Apifox」。上传会重新生成，并先列出路由、项目、目标 ID 和策略。取消不发送。首次建议选择测试模块，先核对预览，再确认上传。上传包含路径、类型、字段名及文档注释，注意清理敏感信息。
- KEEP_EXISTING 保留匹配项，适合只新增。AUTO_MERGE 合并，OVERWRITE_EXISTING 覆盖。选择同时作用于接口和数据模型，可能影响共享模型。不移动已有接口，不删除未匹配资源。网络状态不明时先查看远端，插件不自动重发。

## 支持范围

- 纯 Rust 词法及声明解析，适用于每文件一个主要类型的常规 Spring Java 项目。识别 Controller、RestController、常用 Mapping 和指定单一 HTTP 方法的 RequestMapping。跳过 Feign 包、FeignClient 和接口声明。
- 支持单个字面量路径、JSON 请求体、路径、查询、请求头和 Cookie 参数、简单查询对象、泛型包装、集合、Map、枚举常量名、record、一般字段和继承。读取方法与字段 Javadoc 正文、NotNull / NotBlank / NotEmpty、JsonProperty 和 JsonIgnore。
- 不运行 Java，不读取依赖 JAR。动态路径、组合注解、多路径、multipart、复杂嵌套类型、自定义序列化、校验分组、枚举编码和非 JSON 响应未完整支持。部分情形会停止生成，其他情形可能缺失字段。请以实际预览为准。
- 不主动建立全仓索引。单方法只跟进该方法签名的依赖，优先按包路径读取，再查询 IDE 符号，必要时按文件名查找。一次生成最多 128 个模型，类型深度上限 32，单文件 1 MiB。实例内缓存最多 128 个文件且源文本合计最多 4 MiB，按内容校验。宿主释放实例后缓存失效。实际内存还包括解析结构、预览文档和 WASM 运行时。
- 使用宿主任务进度和取消接口。取消在解析依赖和发送前检查，已发送的请求无法撤销。实际速度、内存和 UI 响应需在目标 IDE 实测。

## 验收建议

先在同一个 Controller 预览两次，修改关联 DTO 字段后再预览，确认最新字段可见。切换到另一方法并确认只包含对应的路径。检查 Feign 拒绝、同一路径不同 HTTP 方法、重复路由报错。测试模块中分别验证取消、新增、重复上传保留、修改合并，确认无关接口不受影响。冷启动和重复预览分开记录时间，网络耗时单列。

[OpenIDEA 插件文档](https://github.com/l0ng-ai/openidea/blob/v0.1.60/plugins/README.md) · [Apifox 导入](https://apifox-openapi.apifox.cn/api-173409873) · [Apifox 导出](https://apifox-openapi.apifox.cn/api-173411997)
