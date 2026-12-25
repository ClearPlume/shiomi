# Shiomi：一条输入如何走完

项目为何保留这些会话边界、编辑后哪些内容进入下次请求，见[项目设计](design.md)。这里记录实现进度和可以手动推演的样例。

用户可以修改过去的输入，也可以修订模型说过的话。因此历史需要保留“一次用户输入”的边界，也要保留这一轮内每次模型响应的边界。

目标路径：前端把 directive 交给 Session；Craft 用已有 Program 和新的 Launch 构造请求。一次模型响应形成一个 Burn：模型说的话、思考概述和工具调用属于 output，工具执行结果或未执行的原因属于 results。若需要工具，结果随下一次请求发给模型，下一次响应形成下一个 Burn。一轮结束后将 Launch 纳入 Program。

## 现在接到哪里

OneShot 已用 DeepSeek Flash 和 Messages 完成真实的 `get_time` 调用。模型收到了本机带 UTC 偏移的 RFC 3339 时间并返回答案，进程退出码为 0。验证使用独立提示词和权限配置。真实服务商上的编辑后续聊尚未验证。

实例默认使用 `~/.shiomi`，可通过 `--home` 指定其他目录。CLI 首次启动时，缺失的 `<home>/settings.toml` 会用只含注释的模板创建，配置继续取默认值。在 `[tools.get_time]` 下用 `enabled` 和 `policy` 分别设置启用状态和全局策略，默认值为 `true` 和 `"ask"`。仍可读取旧的三态字符串，`disabled` 映射为禁用且策略为 Ask。下次保存全局设置时写入新格式。见[执行策略](design.md#工具启用与执行策略)。OneShot 读到 stdin 结束后才发起请求，若有待人工决定的调用，整批不执行，向 stderr 报告工具名并以 1 退出。

配置好 DEEPSEEK_API_KEY 后，在仓库根目录用 PowerShell 运行以下命令。[示例配置](one-shot.toml) 显式引用该密钥变量，只允许自动执行 `get_time`。示例将 `deepseek-flash` 设为默认预设，使用 DeepSeek 的默认协议 Messages，要求目录中有这个精确 ID。示例未配置推理等级，省略推理参数时使用 `Default`，如需复跑旧的 Low 档，在 `one-shot` 后加 `low`。

```powershell
$demo = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString()))
Copy-Item -LiteralPath "$PWD\docs\one-shot.toml" -Destination (Join-Path $demo.FullName "settings.toml")
"请调用 get_time 并原样返回当前时间。" | cargo run --locked -- one-shot --home $demo.FullName
```

[本地 HTTP 测试](../src/frontend/tests/http.rs) 用管道向子进程发送问题，检查三种权限、退出状态、声明和下一次请求中的签名、调用与时间结果。运行 `cargo test --locked --all-targets` 不会触发默认忽略的外部服务商测试。

## 工具阶段从这里开始

### 1. 先用内存工具验证注册和调用

[内存测试](../src/tool/tests.rs) 将无参的 Ping 和接受路径、可选行数的 Read 注册到同一份 Shiomi 工具集合。`schemars` 从参数类型生成 Schema。运行时用 Serde 校验参数，保留错误字段路径。声明顶层为对象时额外拒绝位置数组，避免 Serde 把 `["a",1]` 当作路径和行数。这里没有执行完整的 JSON Schema 校验。

定位工具后调用 `tool.prepare(&call.arguments)`。失败时可直接用返回的 `Outcome::InvalidArguments` 构造配对结果。成功时用 `prepared.description` 审批，取得决定后调用 `prepared.resolve(cwd, verdict)`。返回值中的 Outcome 用于 `ToolResult::new`，可选结果摘要仅供展示。中止时丢弃待执行调用并自行配对 Aborted。默认参数摘要按输入顺序展示字段，字符串结果保留原文，其他结果使用紧凑 JSON。

### 2. 接通全局工具、Craft 循环和批量审批

[Shiomi](../src/app.rs) 管理工具集合、启用状态和全局策略。tool_names 包含禁用项，specs 仅返回启用项。全局设置先写同目录临时文件，替换成功才更新内存。[Session](../src/frontend/session.rs) 保存会话覆盖，[Batch](../src/app/approval.rs) 在等待审批时独立保存覆盖草稿和逐次决定。审批不会写入全局文件。

[run_launch](../src/flight.rs) 在同一 Launch 内逐次请求。receive 处理一次响应，逐行检查中止，已阻塞的同步读取仍需等返回。resolve_batch 在工作线程准备调用，经 Pilot 和 Relay 送审，提交后依次执行，给每个调用配一个结果。有结果就继续请求，包括全部调用无效的情况。第 20 步结束后仍需继续时以 Length 暂停。Session 仅在 Landed 时提交一次。流中断或请求失败时保留此前完整的 Burn。

#### TUI 操作与验证

使用上面的环境变量并运行 `cargo run --locked -- tui`。在输入行首键入 `/tools` 后按 Enter，用 e 切换启用、g 切换全局策略、s 切换会话策略。Esc 返回聊天。要试用审批，可让已启用的 get_time 在当前会话使用询问策略，然后要求模型调用它。

[工具行与审批](../src/frontend/tui/tools.rs) 共用消息列表。生成时按 index 追加参数，准备完成后按 identity 更新状态。Select 和 Approve 中可用 Space 查看详情。用 1 或 2 决定本次，0 清除，n 编辑拒绝附言，p 修改会话策略草稿，Enter 提交整批。运行时 Ctrl+G 中止。详见[批量审批](design.md#批量审批)。

作者已在 TUI 中用 DeepSeek Flash 和 Messages 手动验证两次 `get_time` 调用。第一次按策略自动执行，模型用工具返回的本地时间作答。第二次会话策略为询问，作者拒绝调用并编辑附言。提交后，模型在回答中复述了 `Denied by user` 和附言，并明确说明没有取得新的时间戳。

[按键与回环测试](../src/frontend/tui/tests.rs) 通过内存终端、真实 Craft 和本地 Messages 响应验证管理页只读、审批中止、附言编辑、策略继承、后续自动执行和结果回传。若代理影响本地 HTTP 测试，可在测试进程中将 127.0.0.1 加入 NO_PROXY。

#### 验收样例

优先扩展[内存流测试](../src/flight/tests.rs)、[前端测试](../src/frontend/tests.rs)和[TUI 按键测试](../src/frontend/tui/tests.rs)。分别核对界面事件、实际调用顺序、历史与下一次请求。

| 输入或操作 | 预期 |
| --- | --- |
| A、B、C 三个调用，先决定 C，再拒绝 B 并附言，最后批准 A | 开始审批时可看全部参数。提交前调用次数为零。提交后依次执行 A、C，三个结果各配对一次，B 的附言随结果回传 |
| 同名 A 拒绝、B 显式允许、C 未选，切换会话策略 | 仅 C 跟随预览。提交后下一步和下一轮沿用新策略，新会话仍继承全局，TOML 不变 |
| 全局 Allow，会话 Ask，审批中选择继承 | 预览自动允许。中止保留 Ask，提交清除覆盖。之后修改全局策略时跟随生效 |
| 禁用已授权工具，修改策略后重新启用 | 灰显行保留两列策略，禁用时不声明。重新启用后使用当前有效策略。旧历史仍可展开 |
| 空闲时修改全局设置，分别模拟写入失败和重启 | 失败提示并保持原值，成功后重启可读。会话覆盖不写入全局配置 |
| 运行中在 /tools 收到审批请求 | 管理页只读且保持打开，顶部持续显示待审批数。Esc 返回审批，聊天草稿保留 |
| Tab、手动决定、n、0、Space、Enter | Tab 可回到已决定项，自动跳转只找待决定项。拒绝默认带附言，可修改或清空。清除决定后重新预览。历史仅可展开。未确认前不执行 |
| 整批自动批准，或 OneShot 管道已读完且仍需询问 | 前者不进入审批模式，后者报告无法审批并非零退出 |
| 提交前、执行中分别按 Ctrl+G | 对照[中止与提交边界](design.md#中止与提交边界)核对每项结果及会话覆盖。无自动请求，等待审批的线程能退出 |
| 持续生成长参数或连续收到心跳时中止 | 可展开查看部分参数。无需等待下一个可见 Delta 即可检查中止，未完成响应不入历史 |
| `length_pairs_incomplete_arguments_with_the_correct_call` | 截断项仅配一次结果，完整项正常审批。仅有截断项也要回传反馈 |
| ContentFilter 带调用，或只返回正文 | 前者正常处理并回传，后者直接落定 |
| 第 20 步分别返回最终正文、多个调用 | 前者正常结束，后者处理完整批才提示上限。均无第 21 次请求，客户端提示不混入历史 |

### 实例配置与系统指令验收

[CLI](../src/main.rs) 通过 [Preflight](../src/app/preflight.rs) 启动，[服务商测试](../tests/common/mod.rs) 通过 [Shiomi::open](../src/app.rs) 读取默认实例设置，跳过目录刷新。CLI 启动时确保固定入口存在。[Craft::fly](../src/flight.rs) 在进入多步循环前通过 `Shiomi::briefing` 调用[指令加载器](../src/prompt.rs)。迁移时把原工具配置放到 `<home>/settings.toml`，指令文件放在 `<home>/system/`，按[设计示例](design.md#实例配置与系统指令)填写 `[system].files`。旧环境变量不再读取，旧文件不会自动搬迁。手改 TOML 后需重启实例。指令文件内容在每次 Launch 开始时重新读取，文件间用两个换行符分隔，不添加标题。

[OneShot 回环测试](../src/frontend/tests/http.rs) 使用临时工作区并检查工具回传前后的系统指令。

在行首输入 `/system` 后按 Enter，或输入 `/` 后用 ↑↓ 选择，再按 Tab 打开[系统指令管理](../src/frontend/tui/system.rs)。每次打开或按 r 时扫描 `system/` 顶层的普通文件。固定入口后依次列出已启用文件和按名称排序的未启用文件。

- ↑↓ 选择文件，Enter 或 Space 查看磁盘原文，↑↓ 滚动，Home / End 跳到首尾，Esc 返回列表。
- e 启用或禁用。新启用的文件追加到加载顺序末尾，Ctrl+↑↓ 移动已启用的文件。成功写入后从下一轮生效，失败时保留原值。
- 运行中只读，Esc 返回聊天或待处理的审批。聊天草稿保持不变。

| 临时目录中的操作 | 预期结果 |
|---|---|
| 运行 `shiomi --home ~/.shiomi/Sakura tui --cwd .` | 启动摘要显示实际配置路径和工作目录。工作目录等于实例目录时显示「同实例目录」，否则显示绝对路径，对话开始后输入框仍显示工作目录 |
| 在空目录启动，再保留、清空或编辑 `settings.toml` 后重启 | 初次显示「已创建模板」，文件只含注释，使用默认值。以后显示「已读取配置」，已有文件原文保留 |
| 在空目录启动，再编辑入口并重启 | 自动生成的 `system/AGENTS.md` 只含注释，首次 briefing 无身份指令。写入 `You are Sakura.` 后下次 Launch 即可读到，重启保留原文 |
| 保留模板注释，另加自写注释，再改写模板注释 | 仅精确匹配的模板注释从 briefing 中移除。自写和改写的注释保留，文件原文不变 |
| 清空入口且不启用其他文件 | 重启不补写，briefing 为空 |
| 新增 `AAA.md`，在 `/system` 查看、启用、移动、禁用 | 入口始终置顶且不可禁用。新文件默认禁用，启用后按列表顺序拼接，禁用后磁盘文件仍在 |
| 交替保存 `/system` 和 `/tools` 的设置并重启 | 两部分设置都保留。若移走已启用的附加文件，下一轮发送前报出缺失文件，修复后可重试 |
| 同一实例另选 cwd，修改指令内容和顺序，再重试旧会话并打开新会话 | 两个会话共享 home，cwd 默认等于 home。新旧会话都从 `<home>/system/` 加载最新内容 |

### 环境快照与工具行验收

[Session](../src/frontend/session.rs) 保存当前的 `home` 和 `cwd`。运行 `cargo run --locked -- tui --cwd .` 可选用启动目录。OneShot 同样支持 `--cwd`，指定的目录必须存在。省略该选项时使用实例 home。切换目录不修改进程工作目录。

发送时先复制会话环境，[Craft::fly](../src/flight.rs) 将其存入 [Launch](../src/program/launch.rs)。[协议](../src/protocol.rs) 每次请求按保留的历史和当前轮重算环境变化点。TUI 进入选择模式后按 e 显示或隐藏环境块，展开的内容不进入用户输入。见[请求回环测试](../src/frontend/tests/http.rs)和 [TUI 测试](../src/frontend/tui/tests.rs)。

| 场景 | 验收点 |
|---|---|
| 四轮环境 A、A、B、A | 历史保存四份快照。三个协议的最终请求只在输入 1、3、4 前提供环境，用户原文不变 |
| 同一轮调用工具后再次请求 | 复用本轮快照。环境块不重复，不插在调用与结果之间 |
| 修改用户输入或模型正文 | 重新发起时按截断后保留的历史比较，修改正文保留原快照 |
| 查看环境 | 默认聊天列表无额外可编辑行，能主动查看发给模型的环境内容 |
| 思考、连续两个工具、思考 | 工具组前后各空一行，组内紧排。审批与历史展开都不重复标题，仍能查看完整参数和结果 |

[TUI](../src/frontend/tui.rs) 用同一个函数生成渲染和滚动定位所需的行。[工具行](../src/frontend/tui/tools.rs) 以青色显示工具名，成功时显示结果摘要，展开后可查看授权来源、完整参数和结果。拒绝用黄色，执行失败用红色。

### 3. 接入内置工具和协议

CLI 已注册 `get_time` 和[九个文件工具](design.md#文件工具)。[文件工具](../src/tool/files.rs) 在审批通过后按本轮 `cwd` 解释路径。Shell 和 MCP 留待后续。

`read_file` 的 `offset` 是从 1 开始的行号，默认取 200 行，最多 1000 行。每页最多 64 KiB 原文，保留原换行符。若 `has_more` 为真，下一页从 `end_line + 1` 开始。单行超过上限时会报错。`edit_file` 要求非空原文恰好出现一次，重叠匹配也计入。

[移动和复制](../src/tool/files/transfer.rs) 要求目标父目录已存在。移动使用系统重命名，跨卷失败时不自动复制再删除。逐项合并按文件名排序，遇到符号链接等非普通条目时报错。使用 `same-file` 识别源和目标指向同一文件的情形，避免覆盖时截断源。长路径摘要缩短两端，审批时用 Space 查看原始路径。

[临时目录测试](../src/tool/files/tests.rs) 和本地 HTTP 回环覆盖以下场景。

用两个不同的临时目录模拟 `cwd` 和 `home`，分别放入内容不同的同名文件。用相对路径读写、列目录和删除，验证只影响 `cwd` 下的目标。再用绝对路径写入 `home`，验证 Ask 时提交前文件不变，允许后覆盖原内容，拒绝时保留原内容。核对模型收到的环境块只有 `home` 和 `cwd`。

分页读取检查 `has_more` 和续读位置，编辑时零匹配和多处匹配均应保持原文。验证递归建目录、非递归列目录、默认拒删非空目录和显式递归删除。禁用 `get_time` 后，声明中仍有九个文件工具。

按[文件工具](design.md#文件工具)的同一套规则分别验证移动和复制，每次重建临时目录。

- 目标文件或目录已存在时，默认失败且两端不变，空目录也一样。显式覆盖同名文件只需一次获准调用。审批摘要能区分覆盖和递归，拒绝后两端不变。复制目录未开启递归时，即使允许覆盖也失败。
- `A/demo` 含 `a.txt` 和内容为 new 的 `same.txt`，`B/demo` 含 `b.txt` 和内容为 old 的 `same.txt`。将前者合并到后者，开启覆盖，复制时另开递归。目标应同时保留 a、b 两个文件，`same.txt` 内容为 new。复制后源目录不变，移动后源目录消失。嵌套同名子目录也按此检查。
- 文件和目录同名时，即使开启覆盖也不能互相替换。模拟成功处理一项后下一项失败，核对磁盘、历史结果和下一次请求，确认已完成的操作没有回滚，错误中能看到已完成项、失败路径和原因。

[Messages](../src/protocol/messages.rs) 已支持工具声明、参数碎片、签名和结果回传。无参数调用在块正常关闭且没有非空参数片段时才采用起始占位对象。原始参数无法编码成对象时，报文用空对象占位，把原文和原因放进错误结果。历史保留原文。协议缺少 id 时用本地 identity 配对回传。DeepSeek 可能只发送思考块起始事件和签名，需保留空思考元素来承载签名。TUI 在流式预览中为思考块保留位置，后续元素出现或本轮落定时，仍为空的思考显示为“│ 思考（无可见内容）”。每轮只显示一次 `Agent` 和回应时间，见[一次发言与一次回应](design.md#一次发言与一次回应)。OneShot 跳过空思考增量。

[Chat Completions](../src/protocol/chat_completions.rs) 按首次出现顺序给调用分配本地位置，按 tool_calls[].index 接收交错的参数片段。assistant 的 tool_calls 后每个结果独占一条 tool 消息，缺少 id 时用本地 identity。启用工具时，按 [DeepSeek 思考模式](https://api-docs.deepseek.com/guides/thinking_mode/) 回传各轮的 reasoning_content，含未调用工具的回答。Echo 记录字段来源，普通 reasoning 仅展示。

[Generate Content](../src/protocol/generate_content.rs) 声明 functionDeclarations，按顺序读取完整 functionCall，保留各 part 的 thoughtSignature。结果合并为一条 user 消息，functionResponse 按调用顺序排列，有 id 才回传。未开启参数分片模式，遇到 partialArgs 或 willContinue 为真时停止解析，避免用不完整参数执行。

本地 HTTP 测试 parallel_calls_round_trip_after_edit 检查两次 get_time 分别获准、拒绝，核对预览、历史和回传，再编辑正文并续聊。作者已确认 Chat Completions，Google Generate Content 也已在 TUI 和 OneShot 跑通文件操作。

Google 的一次 OneShot 日志中，四次工具调用后各有空正文，最终回答末尾还有带签名的空正文。TUI 已按空思考的方式标出「正文（无可见内容）」，保留选择和编辑，提示不进入历史。OneShot 管道输入的审批规则保持不变。

[本地 HTTP 测试](../src/frontend/tests/http.rs) 在临时目录演练“看看现在几点，把时间写入 test.txt，读回来确认，再删除”。检查流式展示、实际文件变化、每次请求中的调用与结果、最终只提交一个 Launch。再编辑读取前的正文并续聊，确认先前的调用及结果仍在请求中，读取调用及结果和后续轨迹已截掉，文件仍处于删除后的状态。

作者已在 TUI 用 DeepSeek Flash 实测 `get_time`、`write_file`、`read_file`、`delete_file`，逐步核对目录和文件变化，并验证工具记录的展开与收起。将策略调为 Allow 后，作者再次用 Messages 跑通这四个调用。文件工具使用相对路径 `test.txt`，模型读回的时间与写入值一致，随后删除文件。

配置好实例和服务商后，在仓库中运行以下 PowerShell 命令，用独立的空目录试跑上述问题。默认 Ask，可在审批时按 Space 检查完整参数。工作目录只决定相对路径的基准，绝对路径仍可访问其他位置。

```powershell
$project = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))
cargo run --locked -- tui --cwd $project.FullName
```

### 模型目录与预设的实施与验收

两个前端均从实例的 [settings.toml](design.md#选择模型与预设) 读取默认预设。升级已有配置时，将 `default_preset` 写在第一个表头之前，再添加对应的 `[presets.<名称>]` 表。只配置密钥不会自动选中模型。要沿用原来的 DeepSeek Flash 和 Messages，可复制[示例](one-shot.toml)开头的默认选择和预设表，保留自己的凭据和工具权限。

讨论时用本机 Python 并行请求过一次七家模型列表，全部成功，共 695 条，耗时约 1.84 秒。仅供估计启动成本，不能作为 Rust 性能或目录数量的验收标准。同步 I/O 可用 `std::thread::scope` 并行拉取，避免串行累加七家等待时间。

本次实测使用以下 GET 地址，保留当时的查询参数。响应结构见下表后的实测记录。

| 服务商 | 模型列表 GET 地址 |
| --- | --- |
| DeepSeek | `https://api.deepseek.com/models` |
| Google | `https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000` |
| OpenAI | `https://api.openai.com/v1/models` |
| OpenRouter | `https://openrouter.ai/api/v1/models` |
| Anthropic | `https://api.anthropic.com/v1/models?limit=100` |
| xAI | `https://api.x.ai/v1/models` |
| Xiaomi | `https://api.xiaomimimo.com/v1/models` |

#### 2026-12-22 模型列表实测

上表地址各 GET 一次，均返回 HTTP 200。OpenRouter 未带密钥，Google 用 `x-goog-api-key`，Anthropic 用 `x-api-key` 和 `anthropic-version: 2023-06-01`，其余用 Bearer。下表只描述本次响应。

| 服务商 | 条数 | 原始 ID | 展示名 | 描述 | 时间 |
| --- | ---: | --- | --- | --- | --- |
| DeepSeek | 2 | `data[].id` | `name` | — | — |
| Google | 75 | `models[].name` | `displayName` | `description` | — |
| OpenAI | 95 | `data[].id` | — | — | `created` Unix 秒 |
| OpenRouter | 488 | `data[].id` | `name` | `description` | `created` Unix 秒 |
| Anthropic | 16 | `data[].id` | `display_name` | — | `created_at` RFC 3339 |
| xAI | 12 | `data[].id` | — | — | `created` Unix 秒 |
| Xiaomi | 7 | `data[].id` | — | — | — |

[服务商实现](../src/provider)已用全部 695 条记录通过本地 HTTP 回放，逐条核对 ID、展示名、描述与时间。同一家未发现重复 ID。目录不从 xAI 的 `aliases` 扩充条目，不用 OpenRouter 的 `canonical_slug` 替换 ID，也不按能力或模态过滤。

- DeepSeek 仅返回 `deepseek-flash` 和 `deepseek-v4-pro`。静态 Flash 值 `deepseek-v4-flash` 未列出。预设示例已更新，旧 ID 是否仍可调用未经验证。
- Google 保留 `models/…` 资源名。Generate Content 构造 URL 时兼容带前缀和旧的裸 ID。本次没有 `nextPageToken`。
- Anthropic 顶层有 `first_id`、`last_id` 和 `has_more=false`。若 `has_more=true`，解析器要求非空 `last_id`。
- OpenRouter 顶层 `total_count=488` 与返回数一致，`links.next=null`。实现会在整批收齐后核对总数。非空下一页链接的形式未经实测。
- 其余四家顶层均只见 `object` 与 `data`。七家实测都只返回一页。多页请求已用本地 HTTP 回环验证，未对真实服务商强制翻页。

各家 `models()` 独立获取完整列表，所有页共用 15 秒请求预算。Google 和 [Anthropic](https://platform.claude.com/docs/en/api/models/list) 分别用 `pageToken` 和 `after_id` 续取。OpenRouter 只沿用原模型列表端点，取下一页链接中的查询参数。重复游标、后续页解析失败或总数不符均返回错误。测试覆盖见 [Google](../src/provider/google.rs)、[Anthropic](../src/provider/anthropic.rs)、[OpenRouter](../src/provider/open_router.rs) 和 [共用列表格式](../src/provider/models.rs)。

#### 目录加载与缓存

[Catalogs::load](../src/catalog.rs) 并行加载七家，返回各自的目录和最近一次刷新错误。单家手动刷新用 `Catalog::refresh`。成功时先按发布时间倒序排列，同一时间或无时间的条目保留原顺序，无时间的排在最后。再将 `provider`、`updated_at` 和 `models` 一起写入同目录临时文件，替换 `<home>/cache/models/<provider>.json` 成功后才更新内存。

刷新失败（包括缺密钥或写入失败）时保留内存中的目录和成功时间。内存中还没有目录时尝试读缓存，拒绝损坏、服务商不符或包含空白 ID 的文件。`error()` 可与可用目录同时存在，下一次成功时清除。`updated_at() == None` 表示没有目录，可以与成功返回空列表区分。`resolve` 只接受本家目录里的原始 ID。

用 `cargo test --locked --lib catalog::` 复跑[临时目录测试](../src/catalog/tests.rs)。

#### 启动进度验收

按[凭据规则](design.md#服务商凭据)在实例设置中填写密钥或环境变量引用。运行 `cargo run --locked -- tui`。检查实例配置、系统指令入口和模型目录三项。七家服务商在目录下按固定位置更新，显示完成数、模型数、回退状态及失败原因。完成后摘要留在空白聊天区，首条消息出现后隐藏，不写入历史。启动途中可按 Ctrl+C 退出。

OneShot 在终端的 stderr 上原地更新模型目录完成数。全部返回后，目录标题标记为 `✓`，有异常时为 `!`，下方按完成顺序列出各家结果。有可用默认预设时才会读取 stdin。重定向 stderr 时省略原地刷新。终端输入支持多行，Enter 换行。在空行按 Ctrl+Z 再按 Enter（Windows）或按 Ctrl+D（Unix）发送。操作提示只在 stdin 为终端时写到 stderr，管道和文件输入仍读到 EOF。用已配置示例预设且有可用 DeepSeek Flash 目录的临时 home 和空 stdin 运行 `shiomi one-shot` 可单独检查启动，随后会因输入为空以 1 退出，不发送对话。实测七家缓存合计 695 条，stdout 为空。另一次显式设置所有密钥为空，DeepSeek 回退到预置缓存，其他需要凭据的目录不可用，OpenRouter 仍可读取公开列表。

#### 默认预设验收

- 用[设计示例](design.md#选择模型与预设)中的 `reasoning = "max"` 启动。`shiomi tui` 继承 Max，`shiomi tui default` 覆盖为 Default，`shiomi one-shot none` 使用 None。两处都省略时使用 Default。命令行参数不写回设置。
- 删除顶层 `default_preset`，或让它指向不存在的名称。再试目录缺失、模型 ID 不存在和协议不受支持。OneShot 应在读取 stdin 前向 stderr 报错，以 1 退出。TUI 应能浏览 `/tools` 和 `/system`，按 Enter 发送时保留草稿，也可直接选型。
- 保留一个有效默认预设，另加一个失效预设。有效项仍应能启动。在工具页和系统指令页分别保存设置，检查默认名称、两项预设和凭据引用均保留。

本地复测使用临时 home 和模拟目录缓存。保持 stdin 管道打开，未配置默认项、名称不存在、模型缺失、协议不支持、目录不可用、未知服务商和无效推理等级七种情况均以 1 退出，stdout 为空。后两种错误指出字段名，未回显错误值。示例配置以及带失效项的有效 Google 默认预设在空输入下均报“输入为空”。另在 Windows 终端用不存在的默认名称启动 TUI，确认首屏说明原因，可进入并退出两个设置页，发送受阻后草稿仍在。

#### 实施顺序

建议按以下顺序实施，每步用本地样例或 HTTP 回环验证。

1. **目录与缓存（已完成）**。验证同名 ID 按服务商隔离、缺少时间的条目排在最后。模拟一家超时或后续分页失败，检查其旧文件与成功时间不变、其他家正常更新。无缓存时单家失败不阻止其他家使用。DeepSeek 的配置键和缓存文件名使用 `deepseek`。
2. **类型与请求（已完成）**。[目录测试](../src/catalog/tests.rs) 覆盖九种 Engine 组合、默认协议、Binding、目录缺失、模型缺失、协议不支持及请求序列化。`Default` 省略开关与档位，Google 保留思考摘要请求。`None` 沿用各家映射，包括 Google 的 MINIMAL 和 xAI 的 low。[HTTP 回环](../src/frontend/tests/http.rs) 验证多 Burn 共用本轮推理等级、运行中拒绝修改、失败后重试及编辑重发使用当前等级，并核对工具往返、签名和历史截断。
3. **配置与启动（已完成）**。见[默认预设验收](#默认预设验收)。
4. **会话推理等级（已完成）**。在行首输入 `/think`，按 Enter 打开列表，用 ↑↓ 移动，Enter 确认，Esc 取消。也可直接输入 `/think max`。右上角显示用户选择的等级。运行中不能修改。[TUI 测试](../src/frontend/tui/tests.rs) 检查切换前后两轮 Launch 各自的等级和 `settings.toml` 原文。多 Burn、重试和编辑重发见第 2 步。

5. **新会话选型（已完成）**。见[新会话选型验收](#新会话选型验收)。

#### 新会话选型验收

- 用未设置默认预设的实例启动 TUI，保留一条未发送的草稿。在行首输入 `/model`，用 ←→ 切换服务商，按 / 输入模型 ID 或展示名的一部分，按 Enter 结束搜索，再用 ↑↓ 和 Enter 选择。右上角显示选定模型和 Default，草稿可以继续发送。
- 在 `/model` 按 r 刷新当前服务商。刷新完成后检查该目录的上次成功时间。刷新失败时仍可从旧目录选择，页面显示错误，其他服务商的目录保持原状。
- 用 `/preset` 浏览名称、模型、协议和推理等级，也可直接输入 `/preset deepseek-flash`。修改本地预设后在列表中按 r 重读，检查失效项标红、详情说明原因、Enter 不应用该项。重读更新预设和默认名称，仍使用启动时加载的服务商凭据。
- 发送首条消息后，再试 `/model`、`/preset` 和直接选择命令。生成中及已有历史时应拒绝选型，保留当前绑定和推理等级。

### 工具阶段之后

以下两项 TUI 体验改进仅记录为待办，暂不讨论设计或实施。

- **执行过程的整体折叠**。参考 claude.ai 和 chatgpt.com。一次 Agent 回应中，最终回答正文之前的内容（包括思考、工具调用及其结果等）可整体折叠和展开。回答完成后默认折叠执行过程，突出最终回答正文，用户可随时展开查看完整过程。流式生成期间的展示行为和具体交互方式留待后续设计。另见[空思考的显示约定](design.md#一次发言与一次回应)。
- **多行文本编辑的光标移动**。适用于输入和消息编辑。
  - 在第一行按 ↑ 移至行首，在最后一行按 ↓ 移至行尾。
  - Ctrl + ↑ 移至当前行行首，Ctrl + ↓ 移至当前行行尾。
  - 其余情况下，↑ 和 ↓ 保持逐行移动。

以下事项待讨论，尚未实现。

- **日志与请求排查**。已有 `env_logger` 和请求体 trace 日志。讨论如何核对某次请求实际携带的系统指令和工具声明，以及敏感内容的处理和保留期限。临时请求预览已撤回。
- **分享导出**。初步考虑 TXT 供直接阅读、JSON 供结构化处理。导出以编辑后保留的历史为准。思考、工具参数与结果、环境路径等内容的分享范围待定。
- **会话持久化**。让会话在进程退出后仍可保留。保存时机、位置、存档格式及其与分享 JSON 的关系待定。
- **恢复续聊**。留待后续。当前 [store](../src/store.rs) 仅定义了可继续和只读两种打开结果，`open` 仍是占位实现。恢复时需讨论 Binding 兼容性和会话授权，暂不承诺能从分享文件恢复。

预留行首前缀约定，`/` 用于客户端命令，`@` 用于引用文件等资源，`$` 用于显式选择技能。目前支持 `/tools`、`/system`、`/think`、`/model` 和 `/preset`。技能由应用独立管理，全局决定启用状态。计划在会话启动时扫描一次目录，将启用技能的名称与描述提供给模型，通过 `load_skill` 按名称加载完整指引。启用技能不自动授权相关工具。

## 收尾验证

接入九个文件工具后，`cargo check --locked --all-targets` 通过，`cargo test --locked --all-targets` 共 95 项通过，20 项真实服务商测试默认忽略。验证分四层。

| 验证方式 | 覆盖内容 |
| --- | --- |
| [文件工具](../src/tool/files/tests.rs) | 临时目录、审批、分页、编辑、移动与复制、合并失败和路径别名 |
| [内存流](../src/flight/tests.rs) | 分块、同帧结束、长度限制、断流、中止和历史组装 |
| [模拟 Fly](../src/frontend/tests.rs) 和 [TUI 按键](../src/frontend/tui/tests.rs) | 历史截断、只读保护、失败后拦截发送、保留草稿、重试和编辑后续聊 |
| [本地 HTTP](../src/frontend/tests/http.rs) | 三种协议的请求 JSON、SSE 增量、本地历史和正文修订后的第二次请求 |

实际使用中观察到过 Google 返回 HTTP 402，错误内容为预付额度耗尽。该次请求只验证了失败路径。后续 DeepSeek OneShot 验证见本页开头。

## 协议如何读写历史

每个 Launch 只产生一次用户输入。Chat Completions 按 Burn 拼接正文，Generate Content 保留各个带签名的 part 和每个调用的边界。Messages 额外保留带签名或伴随工具调用的思考块，并把同一 Burn 的全部工具结果合并为紧跟在调用之后的一条 user 消息。

| 协议 | 系统提示 | 响应元素的边界 |
| --- | --- | --- |
| Messages | 顶层 system | 使用 content_block_delta 的 index，缺失时按相邻片段类型归组 |
| Chat Completions | messages 首条 system 消息 | 连续思考或连续正文各自归组 |
| Generate Content | systemInstruction | 按 parts 顺序处理，签名和调用各自独立，其他连续同类文字归组 |

同一帧带有最后一段文字和终止原因时，协议通过 `Extracted::Final` 将两者一起交给 StreamBody。前端能收到最后一段，Response 也能在组装 Burn 时保留它。没有终止原因就断流仍然算失败。

本地 HTTP 测试使用本机回环地址和假凭据。若环境设置了 HTTP 代理，需要允许 127.0.0.1 直连。

配置[默认预设](design.md#选择模型与预设)及相应的服务商凭据后，可以用 `cargo run --locked -- tui` 进入会话，或将输入通过管道交给 `cargo run --locked -- one-shot`。

ArgumentsInfo::describe 将工具名和参数拼成单行，例如 `read_file  path: src/main.rs; offset: 20; limit: 50`。超过 100 个字符时显示前 99 个字符和省略号，原参数保持不变。

## 从流式预览到历史

Session 每次只允许一个工作线程通过 Fly 读取 Program。Relay 传递流式增量、准备结果、批量审批、执行进度和结束事件。OneShot 等待事件并写入标准输出，TUI 在按键之间轮询。Ctrl+G 请求中止，实际停止时间取决于 Pilot 下一次检查，不能打断已经阻塞的同步读取。

- 收到 Landed 时，Session 追加一次已落定的 Launch，包括 Aborted 和 Failed。TUI 从 Program 重建可选行，未完成的预览随之消失。
- 最后一轮为 Failed 时，TUI 在 Agent 名下用红色 ✗ 显示错误。这一行不能作为模型正文编辑。直接发送会保留草稿，提示“上一轮请求失败，请先重试或编辑历史”。选中用户输入按 r 重试，或按 Enter 编辑。
- 缺少本地密钥时不能选用对应模型或预设，发送受阻时输入框保留草稿。若普通发送已进入后台但收到 Grounded，TUI 恢复刚提交的输入，并把等待期间新写的草稿接在后面。Grounded 时没有 Launch 可以提交。若此前修改了历史中的用户输入，旧轨迹已在发起前截断。
- 只读会话和正在响应的会话不能发送、重发或编辑。TUI 按 Esc 选择，Enter 编辑，r 重发选中的用户输入。编辑正文后回到输入模式。

[模拟 Fly](../src/frontend/tests.rs) 记录收到的历史和本次输入。[TUI 测试](../src/frontend/tui/tests.rs) 用按键和内存终端核对编辑、重发和中止。

## 手动跑一次 Response

下面用内存测试构造五个 Chunk。Messages 可以产生其中的工具调用和签名。每行一个 Chunk，括号里的数字是输出元素的 index。

~~~text
1  (0) Reasoning("需要先")
2  (0) Reasoning("读取文件")，(0) Echo(签名)
3  (1) Text("我来检查。")，(2) ToolCallStart(id, "read_file")
4  (2) ToolCallDelta('{"path":')
5  (2) ToolCallDelta('"a.txt"}')
~~~

接收时把七个 Piece 按到达顺序追加进 Response.pieces。用于展示的增量另放入 pending。第二个 Chunk 的思考文字可以展示，签名只保存。第四和第五个 Chunk 都会产生带 index 的参数增量。即使一个 Chunk 没产生任何展示事件，流也没有因此结束。

finish 时按 index 归组，组内按到达顺序拼接，按元素顺序输出：

~~~text
0  Reasoning("需要先读取文件")，echo = 签名
1  Text("我来检查。")
2  ToolCall(read_file, arguments = {"path":"a.txt"})
~~~

第四个 Chunk 到达时参数还不是完整 JSON；组装时保留同一调用的完整参数字符串。这里的 index 只用于组装本次模型响应，与调用和执行结果之间的 identity 不同。

若第五个 Chunk 尚未到达就收到 Length，保留第四个 Chunk 中的原始参数。若 JSON 解析报告意外到达输入末尾，生成同一 identity 的 Outcome::IncompleteArguments。Messages 将该反馈编码到后续请求中。若连接直接断开且没有终止原因，则按断流处理。

## 编辑后的历史

- 改 directive：保留此前的 Launch，丢弃本轮旧轨迹和后续 Launch，以新 directive 重新发起。
- 改模型正文时，只替换选中的 `Content::Text` 字符串，截断该 Element 之后的输出以及后续 Burn 和 Launch。留下的元素保留各自的 `echo`，工具结果按 `identity` 随对应调用保留或移除。保留当前 `Burn.stop`，以 `Landing::Stop` 收束，等待下一次用户输入。
- 编辑历史不回滚工具副作用。删除一次写文件的记录之后，下次读到的仍是磁盘上的当前内容。

### 编辑正文时保留思考

假设同一个 Burn 的 output 如下，括号中为签名，results 中有 read_file 的结果 8080。

~~~text
思考 A (a) → 正文「我查下配置」→ 思考 B (b) → read_file (c) → 正文「待读取」
~~~

把「待读取」改成「已查到」时，保留 A、B、签名 a、b、c、调用和结果 8080。若改的是「我查下配置」，则只保留思考 A 及其签名和修订后的正文。思考 B、读取调用、末尾正文和读取结果 8080 一起移出历史。

即使思考「我想看 A」紧挨着正文「看 A」，把正文改成「看 B」后，Program 和下一次 Fly 读到的历史仍保留原来的思考和签名。Messages 和 Generate Content 回传带签名的思考和修订后的正文。Chat Completions 根据工具启用情况和原始思考字段决定是否回传思考。

## 工作笔记：认得类型，却想不起下一行怎么写

重写 Response 时，Chunk、Piece、Delta、Element 每个名字都认识，面对 pieces 字段却想不起当时打算存什么，也说不出究竟缺了哪条信息。看到上面五个 Chunk 后，原来的决定一下子回来了：“先追加，结束时再按 index 拼。”没有学到一个新类型；具体输入让原本分散的关系重新串成了一次可以在脑中运行的过程。

下次遇到同样的停顿，不用等程序能运行，也不用先说清自己不知道什么。挑停住的那一行，写一份具体输入；再补一个必须和前一片拼起来的片段，记下每一步保存什么、显示什么、最终留下什么。把能唤回设计的那个例子留在这里。
