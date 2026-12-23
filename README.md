# open-apifox-sync

在 OpenIDEA 的 Java 编辑器中，右键预览 Spring 接口生成的 OpenAPI 文档，确认后同步到 Apifox。可以只上传光标所在的方法，也可以上传整个 Controller。

插件按需读取源码和相关类型，跳过 Feign 客户端，不在后台持续扫描项目。预览无需令牌，也无需启动后端服务。

## 安装与更新

适用于 OpenIDEA 0.1.60（插件 API 1.23），由社区开发者 chenhai8 维护。

- **安装包**　从 [GitHub Releases](https://github.com/chenhai8/open-apifox-sync/releases) 下载签名的 `.oiplugin` 文件，在 **Settings → Plugins → 齿轮菜单 → Install Plugin from Package File…** 中选择该文件。
- **插件市场**　收录后，在 **Settings → Plugins → Available** 搜索 `open-apifox-sync`，核对发布者为 `chenhai8`。后续可通过 **Update All Plugins** 更新。

使用过旧 ID `open-apifox-sync` 的开发版时，请先记录映射和覆盖策略，停用旧版，再安装 `chenhai8.open-apifox-sync` 并重新配置令牌和映射。

## 快速开始

### 1. 预览接口

打开 `src/main/java` 下的 Controller，将光标放在方法声明、方法体或 Javadoc 内，右键打开 **Apifox · 接口同步**。

在 Java 编辑器内按 **Alt+U**，或直接点击右键菜单第一层的 **上传当前接口到 Apifox…**，即可打开当前接口的上传确认框。预览、整类上传和配置仍在 **Apifox · 接口同步** 子菜单中。快捷键若已被占用，请在 Keymap 中搜索“上传当前接口到 Apifox”重新绑定。

| 同步范围 | 本地预览 | 上传到 Apifox |
| --- | --- | --- |
| 光标所在的方法 | 预览当前接口 | 上传当前接口到 Apifox… |
| 当前类的所有已识别接口 | 预览当前 Controller | 上传当前 Controller 到 Apifox… |

预览包含当前编辑器中尚未保存的修改。在只读 JSON 页签中查看 `paths` 下的路由和 `components.schemas` 下的数据模型。

### 2. 连接 Apifox

打开 **工具 → Apifox · 配置项目映射**，输入 Apifox API 访问令牌，点击 **保存并测试**。已有令牌时留空即可测试已保存的令牌。

新令牌会替换 OpenIDEA Secrets 中的旧值。测试只读取可访问的项目列表，不要求先配置映射。能看到项目并不代表有导入权限。

### 3. 设置模块映射

1. 选择 **项目映射** 或 **全局映射**，点击 **添加映射**，启用该行。
2. 选择代码模块。在 Apifox 项目下拉框中按项目名、团队名或 ID 搜索，选定项目后选择分支、模块和接口目录。默认使用主分支，目录留空时按 Controller 自动匹配。
3. 选择覆盖策略，点击 **保存并使用当前映射**。仅保存当前选中的范围。

**项目映射** 按 Git 远端识别仓库，同一远端的 Worktree 和独立克隆在本机共享配置。没有远端时，插件会尝试识别 Worktree 主目录，否则按本地目录保存。

**全局映射** 由主动选择它的仓库共用，修改会影响这些仓库。切回项目映射并保存，即可恢复该仓库的独立配置。

### 目录自动匹配

手动指定的目录优先。目录留空时，上传前只查询当前项目、分支和模块的接口目录。目录名取类 Javadoc 的第一行正文，没有正文时依次使用 `@Tag(name="…")` 或 `@Api(tags="…")` 的单个字符串。没有标题时使用根目录。

- 唯一同名目录直接复用，包括子目录。存在多个同名目录时，请手动选择。
- 未找到同名目录时，确认框会提示新建。确认后通过 [x-apifox-folder](https://docs.apifox.com/x-apifox-folder/) 在根目录下创建，取消不会创建目录。
- 单个接口和整个 Controller 使用相同规则。不会移动已有接口。类注释改名后请核对目录，避免重复创建。

### 4. 确认上传

回到编辑器，右键选择对应的上传命令。插件会重新生成文档，请核对确认框里的路由、目标项目、分支、模块、目录和覆盖策略。取消确认不会发送文档。

| 覆盖策略 | 匹配已有接口或模型时 |
| --- | --- |
| 保留已有内容 · 只新增 | 保留已有内容，适合只上传新增接口 |
| 自动合并 | 将新文档合并到已有内容 |
| 覆盖 | 用新文档替换匹配的内容 |

策略同时作用于接口和数据模型，修改共享模型可能影响其他接口。插件不会移动已有接口或删除未匹配资源。请求发出后无法撤销，网络中断时请先检查 Apifox 中的结果，再决定是否重新上传。

## MyBatis-Plus 分页

Controller 直接接收 `Page<T>`、`IPage<T>` 或 `PageDTO<T>` 时，仅生成 `current`（当前页码）和 `size`（每页条数），不读取入参泛型 `T` 的源码。普通分页参数展开为两个可选查询参数，带 `@RequestBody` 时保留为 JSON 对象。单独声明的查询 DTO 仍正常解析。

分页响应（如 `R<IPage<ReportVo>>`）包含 `records`、`total`、`current`、`size` 和 `pages`，其中 `records` 按实际返回类型生成字段。

## 内部类

DTO 中声明的内部类可作为字段或列表元素，例如 `List<@NotNull(message = "不能为空") Rule>`。内部模型以外部类名作为前缀，如 `DailyReportPushDto_Rule`。元素注解不会把可选列表误标为必填。

## DTO 校验与时间格式

请求体和查询 DTO 的 `@NotBlank`、`@NotNull`、`@NotEmpty` 字段会标为必填。字段说明保留 Javadoc，并附上校验注解和字符串形式的 `message`。`@Size`、`@Min`、`@Max`、`@Pattern` 等规则仅写入说明，不单独触发必填。插件不推断运行时校验组。

`@JsonFormat` 和 `@DateTimeFormat` 使用相同的字面量 pattern 时只展示一次，不同时分别标注 JSON 和 Spring 参数格式。时区取自 `@JsonFormat` 的 timezone。格式写入说明，不执行时间转换或解析 Java 常量。

已有接口若使用“只新增”会保留原文档。需要更新字段说明时，请预览后选择自动合并，注意共享模型的影响。

## 常见问题

**找不到代码模块？** 候选模块需要在 `src/main/java` 下包含 `*Controller.java`，并排除 feign 目录。如果同一模块匹配多条启用的映射，请只保留一个目标。

**项目或目录列表不可用？** 点击 **刷新目标列表**。仍无法获取时，展开 **手动填写目标 ID**，填写项目和模块的数字 ID，点击 **应用到当前行** 后保存。分支和目录 ID 可留空。切换账号或远端改名后，请刷新、核对并重新保存映射。

**哪些 Spring 写法能识别？** 支持常见的 `@Controller`、`@RestController`、单路径映射和指定单个 HTTP 方法的 `@RequestMapping`。可解析 JSON 请求体、路径和查询参数、请求头、Cookie、泛型、集合、枚举、record、继承字段和 Javadoc。跳过 Feign 包、`@FeignClient` 和接口声明。

**为什么预览中有字段缺失？** 插件静态解析 Java 源码，不读取依赖 JAR。动态路径、多路径、组合注解、multipart、自定义序列化及复杂嵌套类型等场景可能解析不完整。单次生成最多处理 128 个模型，类型深度上限为 32，单文件上限为 1 MiB。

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

## 许可证

插件代码采用 [MIT 许可证](LICENSE)。安装包同时附带 [OpenIDEA SDK v0.1.60](https://github.com/l0ng-ai/openidea/tree/v0.1.60) 的 [Apache License 2.0](LICENSE.txt) 和 [NOTICE](NOTICE)。

[发布指南](PUBLISHING.md) · [OpenIDEA 插件文档](https://github.com/l0ng-ai/openidea/blob/v0.1.60/plugins/README.md) · [Apifox 导入接口](https://apifox-openapi.apifox.cn/api-173409873)
