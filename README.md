# Shiomi · 潮见

> 看不同的水映同一朵 Sakura

Shiomi 是用 Rust 编写的个人 AI Agent 运行时，支持多服务商、多协议接入。你可以逐项审批模型提出的工具调用，也可以回到过去，修改自己的提问或模型的回答，沿着修订后的历史继续对话。

不同前端可以共用同一套会话管理、历史编辑和工具执行逻辑。服务商与协议独立建模，同一协议的实现可以供多家服务商复用。新增工具通过类型化接口注册，沿用已有的审批和结果回传机制。

## 一次可以改写的工具对话

**如果模型已经删掉了文件，回到删除之前改写它的回答，会发生什么？** 先看一次简化的执行记录。

```text
你      把当前时间写入 test.txt，读回来确认，然后删除。
Agent   我先查一下时间。
        ▸ get_time              → 10:24:08
        ▸ write_file  test.txt  → 已新建，写入 1 行
        我来核对文件内容。
        ▸ read_file   test.txt  → 读取 1 行
        ▸ delete_file test.txt  → 已删除
        内容与写入的时间一致，文件已删除。
```

假设「我来核对文件内容」和 `read_file` 来自同一次模型响应，删除发生在下一次响应。现在把这句话改成「我读到了 10:24:08」。

- **历史里**保留取时、写入、读取及其结果，删除操作和最后的回答被截去。
- **磁盘上**文件仍然不存在。编辑历史不会撤销已经发生的操作。
- **下一次请求里**模型能看到修订后的正文和读取结果。若你再问「文件还在吗」，它需要重新检查磁盘才能确认现状。

这条路径有[本地 HTTP 回环测试](src/frontend/tests/http.rs)覆盖。测试同时检查界面收到的事件、实际文件变化、保留的历史，以及编辑后发给模型的请求。

## 当前实现

- **前端**　[TUI](src/frontend/tui.rs) 提供交互式终端，支持多轮对话、历史编辑和人工审批。[OneShot](src/frontend/one_shot.rs) 从标准输入读取一次提问，流式输出回答，可接入命令行管道。
- **模型接入**　支持加载七家服务商的模型目录。[Engine](src/engine.rs) 已接入三种流式协议，共九种服务商与协议组合，见下表。
- **内置工具**　共十个，包括 `get_time` 和[九个文件工具](docs/design.md#文件工具)，支持文本读写与精确替换、文件删除、目录浏览与增删、路径移动和复制。

| 协议 | 服务商 |
| --- | --- |
| [Messages](src/protocol/messages.rs) | DeepSeek、Anthropic、Xiaomi |
| [Chat Completions](src/protocol/chat_completions.rs) | DeepSeek、OpenAI、OpenRouter、xAI、Xiaomi |
| [Generate Content](src/protocol/generate_content.rs) | Google |

各家的模型列表均有[实测记录](docs/implementation.md#2026-12-22-模型列表实测)。取时、写入、读回和删除文件的完整流程已在 DeepSeek 和 Google 的真实模型上验证。

## 快速开始

准备支持 Rust 2024 Edition 的近期稳定版 Rust 和 Cargo。以下命令在仓库根目录用 PowerShell 运行。

### 先试一次工具调用

在当前环境中设置 `DEEPSEEK_API_KEY`。下面的命令创建独立的临时实例，使用[示例配置](docs/one-shot.toml)，不会覆盖已有的 `~/.shiomi`。

```powershell
$demo = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))
Copy-Item ./docs/one-shot.toml (Join-Path $demo.FullName "settings.toml")
"Call get_time and return the exact result." | cargo run --locked -- one-shot --home $demo.FullName
```

示例通过 `api_key = "$DEEPSEEK_API_KEY"` 引用环境变量，选择 DeepSeek 的 `deepseek-flash` 和默认协议 Messages，仅允许 `get_time` 自动执行。这会发起真实 API 请求，可能产生费用。OneShot 读到输入结束后发送问题，若某批调用仍需人工审批，整批都不执行并以非零状态退出。

### 进入交互终端

沿用上面的实例，用当前目录作为本次会话的工作目录。

```powershell
cargo run --locked -- tui --home $demo.FullName --cwd .
```

| 操作 | 用途 |
| --- | --- |
| `/model`、`/preset` | 在首次发送前搜索模型或选择预设 |
| `/think` | 切换后续请求的推理等级 |
| `/system`、`/tools` | 管理系统指令、工具启用状态与执行策略 |
| 审批时按 Tab、1 / 2、Enter | 切换调用，允许或拒绝本次调用，最后统一提交 |
| Ctrl+G | 请求中止当前轮次 |
| Esc 后按 ↑ / ↓、Space | 浏览历史，展开工具参数、结果与授权来源 |
| 选中消息后按 Enter 或 r | 编辑用户输入或模型正文，r 可直接重发选中的用户输入 |
| 选择模式下按 i 或 q | 返回输入或退出 |

省略 `--home` 时使用 `~/.shiomi`。每个实例从自己的 `settings.toml` 读取设置，从 `system/AGENTS.md` 加载 Agent 指令。每轮开始时重新读取指令文件，同一轮内的多次请求共用这份内容。没有默认预设时也能进入 TUI，在发送前手动选型。详见[实例配置与系统指令](docs/design.md#实例配置与系统指令)。

**文件访问范围**　`--cwd` 决定相对路径的解析位置，默认等于 `home`。工具也接受绝对路径，访问范围由操作系统权限决定。文件工具默认逐次询问，获准读取的内容会作为工具结果发送给模型服务商。

## 设计与实现

项目使用 Rust 2024 Edition。Ratatui 和 Crossterm 负责终端渲染与输入，clap 解析命令行参数，ureq 发送同步 HTTP 请求，Serde 处理 JSON 报文与 TOML 配置。完整依赖见 [Cargo.toml](Cargo.toml)。

### 用两层历史表达一次对话

一次用户输入可能引发多次模型响应，每次响应又可能包含多个工具调用。Shiomi 用 `Launch` 标记用户发起的一轮，用 `Burn` 标记其中一次模型响应和对应的工具结果。

```text
Program                         会话历史与服务商、协议、模型绑定
└─ Launch                       用户输入、环境快照、推理等级、整轮结束状态
   ├─ Burn                      一次响应及其停止原因
   │  ├─ output[]               正文、思考概述、工具调用及各元素的协议签名
   │  └─ results[]              每次调用的执行结果或未执行原因
   └─ Burn …                    模型根据结果继续回答
```

这两层边界对应两种编辑操作。[Session](src/frontend/session.rs) 在修改用户输入时截去这一轮及以后所有轮次，立即重新发起。修改模型正文时只替换选中的文本，保留所在 Burn 的其他元素、签名和工具结果，截去后续步骤与轮次，等待用户继续输入。

### 从流式预览到完整历史

[Craft](src/flight.rs) 在工作线程上通过同步 HTTP 读取 SSE，借助 `Pilot` 和[消息通道](src/frontend/relay.rs)与前端交换增量和审批决定。等待审批时，TUI 主线程仍能处理按键和绘制界面。

模型可能刚输出工具名，参数 JSON 还只到 `{"path":`。[Response](src/flight/response.rs) 此时就能把参数片段交给界面预览，等收到停止原因后才按位置组装完整元素。若连接提前断开，未完成的响应不会进入历史，本轮此前完成的 Burn 仍然保留。

这里有三个容易混淆的标识。响应内的 `index` 用来拼接交错的片段，本地 `identity` 将调用与结果配对，服务商给出的 `id` 用于协议往返。同一个响应连续调用两次同名工具时，用户可以批准一次、拒绝另一次，模型能分别收到对应结果。

### 先审批整批调用，再按顺序执行

[Tool](src/tool.rs) 用 Rust 关联类型定义参数和输出。注册时由 schemars 从参数类型生成 JSON Schema，调用时由 Serde 反序列化。准备成功的调用把类型化参数和工具实例封装在一次性闭包里，留在工作线程等待决定。

全局设置决定工具是否启用，启用后默认询问。会话可以覆盖全局策略，用户也可以只对某次调用作决定。[审批草稿](src/app/approval.rs)统一提交后，获准项按模型输出顺序串行执行。即使调用被拒绝、参数无效或工具执行失败，也会产生配对结果供模型继续处理。每轮最多完成 20 次模型响应。

### 运行时选型，编译时检查协议组合

[Catalog<V>](src/catalog.rs) 从服务商目录按原始 ID 解析模型。[Engine](src/engine.rs) 根据用户选择分派到泛型请求函数，由 `V: Serves<P>` 和 `P: Protocol` 约束服务商与协议的组合。服务商处理端点、认证和推理参数映射，协议负责把同一份本地历史转换成各自的报文。

启动时并行加载各家服务商的模型目录，分别缓存。某家刷新失败时可回退到上次成功的目录。全部返回后逐项校验预设，单个失效预设不会阻塞其他有效选择。

## 验证与当前边界

```sh
cargo check --locked --all-targets
cargo test --locked --all-targets
```

默认测试使用内存数据、临时目录和本机 HTTP 服务，无需真实 API 密钥。[真实服务商测试](tests)默认忽略。

| 验证入口 | 重点 |
| --- | --- |
| [流式响应与执行循环](src/flight/tests.rs) | 参数截断、断流、中止时机、批量执行顺序和步数上限 |
| [文件工具](src/tool/files/tests.rs) | 分页读取、重叠匹配、路径别名、合并中途失败后的磁盘状态 |
| [TUI 按键与渲染](src/frontend/tui/tests.rs) | 审批草稿、历史编辑、重试、选型和推理等级切换 |
| [HTTP 回环](src/frontend/tests/http.rs) | 各协议的流式事件、调用与结果配对、编辑后的请求重建 |
| [目录与选型](src/catalog/tests.rs) | 缓存回退、模型身份、服务商与协议组合、推理参数序列化 |

当前 CLI 每次启动创建一个内存会话，退出后不会保存对话。每次请求从保留的历史重建上下文，尚无自动压缩或跨会话记忆。已有历史的会话暂不支持切换模型。文件工具操作本机路径，尚无附件上传、Skills、Shell 或 MCP 支持。

进一步阅读可从[架构与调用链](docs/architecture.md)、[交互与设计约定](docs/design.md)和[实现笔记与复测步骤](docs/implementation.md)开始。
