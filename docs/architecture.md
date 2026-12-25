# Shiomi 架构

Shiomi 是用 Rust 编写的支持多服务商流式对话的个人 AI Agent 运行时，采用同步 I/O。它要支持一种具体的交互：模型可以调用工具、读到结果后继续回答；用户也可以回到过去，修改自己的输入或模型的正文。为此，系统必须同时回答两个问题：这次请求怎样适配服务商，以及这次响应在会话里处于什么位置。

## 当前的对话流程

OneShot 和 TUI 通过同一个 Session 发起请求。一次输入走完以下路径。

1. Session 让工作线程通过 Fly 调用 Craft。Craft 将 Program 中的历史和本轮新建的 Launch 一起交给协议层，本轮输入只出现一次。
2. 协议把系统提示、工具声明、用户输入、模型输出和工具结果编码成请求。Craft 发送 HTTP 请求，StreamBody 读取 SSE，Response 一边保存 Piece，一边产生供前端显示的 Delta。
3. Craft 通过 Pilot 报告增量，Relay 把增量送回前端。收到终止原因后，Response 组装 Burn，Craft 处理工具并将 Burn 追加到 Launch，按需继续请求，结束时记录 Landing。
4. Session 收到 Landed 后才把 Launch 追加到 Program。TUI 从已提交的历史重建显示行。中途断流时，尚未组装完成的文字会随预览一起消失，详见[结束状态与续聊](design.md#结束状态与续聊)。

Messages、Chat Completions 和 Generate Content 都可以在同一轮内处理工具调用并继续请求，最多完成 20 次响应。Responses 和 Google Interactions 仅有端点声明，尚未实现 Protocol。将来接入时，编辑截断后的首个请求必须能从本地保留的历史重建，不能通过远端续接标识引用已删除的内容。

## 全局资源与会话

一个实例运行一个 Agent。全局指当前实例，工具、设置和将来的技能由其各会话共享。当前 CLI 启动一次只创建一个 Session，应用和会话的生命周期重叠。下表描述当前分工，验证情况见[实现笔记](implementation.md#现在接到哪里)。

| 归属 | 职责 |
| --- | --- |
| Shiomi | 管理应用生命周期、全局设置和唯一一份已注册工具集合。将来的技能也由应用管理。 |
| Settings | 读写全局 TOML，保存服务商凭据配置、模型预设、默认选择、系统指令顺序和工具设置。工具实例与运行时资源由工具集合管理。 |
| Session | 协调 Program、执行线程和前端交互。按工具名持有当前会话的可选策略覆盖，未覆盖时读取当前全局策略。 |
| Craft | 通过当前服务商、协议和模型发起请求，访问全局工具，控制整个 Launch 的执行。 |
| Program | 保存 Binding 和历史。Binding 记录服务商、协议、模型，供恢复会话时判断兼容性。 |

每次请求都从全局集合取得当前启用的工具声明。Craft 无需另存一份集合，Binding 也不保存工具清单。禁用或移除工具后，旧调用、结果和展示摘要仍可回看，工具清单变化本身不会让会话变成只读。模型切换、跨协议历史转换和会话持久化以后再讨论。

[Shiomi](../src/app.rs) 通过 Arc 共享工具实例与设置。Craft 持有应用句柄。运行中的 Launch 持有读锁，手动修改全局设置需要取得写锁。[工具管理](design.md#工具管理与状态栏)展示全部工具，包括不向模型声明的禁用项。轮次运行期间管理页只读。

会话只保存显式覆盖，不复制全局配置。覆盖不能改变工具启用状态。审批草稿需要区分“未修改会话设置”和“清除原有覆盖”。后者立即预览全局策略，取消时仍能恢复原会话策略。会话持久化和恢复时的授权处理留到以后讨论。

## 系统指令如何进入会话

Shiomi 先由 `--home` 确定实例工作区，未指定时使用 `~/.shiomi`。CLI 启动时为缺失的 `<home>/settings.toml` 创建注释模板，再读取服务商凭据配置、工具设置和系统指令的加载顺序。`/tools` 和 `/system` 共用设置写入逻辑。各自只改动对应部分，先保存文件，再更新内存。

每次 Launch 开始时，Craft 向 Shiomi 获取系统指令。Shiomi 按[系统指令的加载规则](design.md#实例配置与系统指令)先读 `<home>/system/AGENTS.md`，再读取已启用的文件，拼成 briefing。Craft 在本轮每次请求时将同一份 briefing 交给协议。Program 不保存系统指令或其引用。

## 环境信息如何进入请求

实例持有长期工作区 home，会话持有默认指向 home 的 cwd。工具实例全局共享，因此文件工具解析相对路径时应使用本轮的 cwd，避免另一个会话的项目目录影响本次调用。

每个 Launch 在发起时保存一份完整的环境快照。这样只看一轮就能知道当时的环境，编辑历史后也无需同步维护“上次已发送环境”。同一 Launch 的各个 Burn 共用这份快照。

协议按历史顺序处理已保留的 Launch 和正在运行的 Launch，比较相邻快照，按[环境快照与会话工作区](design.md#环境快照与会话工作区)决定在哪些输入前提供环境信息。协议中的 user 角色可以承载客户端提供的事实；只有用户自己的输入属于 directive。环境不改写 briefing，也不占用工具调用和结果的位置。

## 工具接入后的目标示例

假设用户说“读一下配置，告诉我端口”。目标流程如下：

1. 前端把输入作为 directive 交给 Session。Session 持有 Program，会话执行器 Craft 为这次输入创建一个 Launch。
2. Craft 把已结束的 Launch 和正在进行的 Launch 一起交给协议层。第一次请求中，当前轮尚无 Burn。协议按需在 directive 前提供环境快照。
3. 模型要求读取配置。此次响应形成第一个 Burn。工具调用属于模型，因此记入 output；本地批准并执行后，读取结果记入同一 Burn 的 results。
4. Craft 再次构造请求。此时同一个 Launch 里已经有调用和结果，模型据此回答“端口是 8080”。这次响应形成第二个 Burn。
5. 本轮结束，Session 将完成的 Launch 纳入 Program。用户看见两次模型响应，历史里只有一次用户发起的轮次。

因此 Program 保存 Binding 和各轮 Launch；Launch 保存环境快照、directive、trajectory 和 landing；trajectory 中的 Burn 记录一次响应及其工具结果。旧稿里的 Mission、Maneuver 可分别对照今天的 Program、Launch。旧稿还让 Burn 判定是否继续；新结构里 Burn 是历史数据，控制循环属于 Craft。

## 工具定义与运行时调用

直接定义工具时实现 [Tool trait](../src/tool.rs)，通过 `RegisteredTool::new` 注册。Craft 通过工具名查找已启用的实例，当前 CLI 通过 `builtins()` 注册 `get_time` 和[九个文件工具](design.md#文件工具)。获准执行时，Craft 将本轮环境快照中的 `cwd` 传给工具。

工具作者按下面的接口组织实现。注册时要求实例满足 `Send + Sync + 'static`，便于工作线程共享。

```rust
pub trait Tool {
    const NAME: &'static str;
    const DESCRIPTION: &'static str;

    type Args: DeserializeOwned + JsonSchema;
    type Output: Serialize;

    fn invoke(&self, cwd: &std::path::Path, args: Self::Args) -> Result<Self::Output, String>;

    fn describe_args(&self, _args: &Self::Args) -> Option<String> { None }
    fn describe_output(&self, _output: &Self::Output) -> Option<String> { None }
}
```

- **参数**由同一份 Rust 结构体定义。注册时从它生成 `ToolSpec.parameters`，调用时用 Serde 反序列化。这样新增或修改字段时不用同步维护一份手写 Schema。路径范围等业务约束由理解参数的工具处理。
- **结果**可以是结构体，也可以是字符串。模型事先只需要知道如何构造参数，结果只要求能序列化。工具可在具体类型仍然可用时生成摘要，例如根据读取行数和总行数显示“读取了 128 行，共 240 行”。两侧返回 `None` 都表示本次使用默认展示，详见[参数与结果的展示](design.md#参数与结果的展示)。

不同工具的关联类型不同，无法直接放进同一个未指定关联类型的 `Vec<Box<dyn Tool>>`。注册时由泛型代码捕获具体工具实例，把参数转换、描述、调用和结果转换封装在统一接口后面。这样不同工具可以共用同一个注册入口，审批前可取得类型化参数的描述，批准后才执行。历史保存调用和结果，不保存闭包和连接。

注册后的工具通过私有 `Prepare` 接口隐藏关联类型。`prepare` 接收原始参数的借用，返回带审批摘要的 `PreparedCall`。其中的一次性闭包持有已校验的参数并借用工具实例。`resolve` 消耗这次调用，拒绝时丢弃闭包，批准时执行并分别返回历史结果和界面摘要。

工具实例可通过 `&self` 使用配置或共享状态。将来接入 MCP 时，可以给运行时定义增加注册入口，让多个工具共享同一个 server 实例。首批内置工具直接调用 Rust 文件和时间 API，无需启动 Shell。

## 服务商、模型和协议

协议按报文格式划分，如 Messages、Chat Completions 和 Generate Content；服务商按实际接入方划分。一个服务商可以提供多个协议，同一协议也可以由多个服务商提供。以下契约让两者可以独立变化：

| 契约 | 它决定什么 |
| --- | --- |
| Provider | 服务商名称、凭据来源和本家完整模型列表的获取。 |
| Catalog<V> | 按本家目录中的原始 ID 解析 `Model<V>`，显示名只用于展示。 |
| Serves<协议> | 服务商是否提供该协议，以及端点、认证头和推理档位的报文形状。端点允许依赖模型名。 |
| Protocol | 如何将 briefing、工具定义和结构化历史投影成请求，如何通过带游标的 extract 将协议事件归一化为 Chunk、Skip、End 或同时含输出和终止原因的 Final。 |

[Engine](../src/engine.rs) 负责运行时选型，Rust 在泛型分派处检查 `V: Serves<P>` 和 `P: Protocol`。服务商可以先声明端点，协议实现就绪后才能用于对话。密钥是否存在、远端是否接受报文、响应是否符合协议仍要在运行时判断。系统提示独立传入，因为有的协议把它放入消息数组，有的放入顶层字段。

[Provider::models](../src/provider.rs) 返回 `Result<Vec<ModelInfo>, Error>`。每家负责列表地址、认证、响应解析和必要的翻页。任一页失败就返回错误。响应格式一致的服务商可复用 [私有函数](../src/provider/models.rs)。目录层只接收完整列表，不接触分页游标。`ProviderId` 用于标识服务商，不负责分派响应解析。

[Preflight](../src/app/preflight.rs) 解析实例设置、确保系统指令入口存在，再并行准备各家目录。每家完成立即报告结果，全部完成后用 [Engine::resolve](../src/engine.rs) 逐项校验预设。每项独立记录结果，失效的预设不妨碍其他项使用。TUI 在后台运行 Preflight，主线程接收事件并绘制进度，OneShot 直接向 stderr 报告。

Settings 保留原始密钥配置和每项预设的 TOML 值。预设字段在目录就绪后分别解析，某项字段拼写或取值错误时，保存工具和系统设置也会保留这一项。TOML 语法错误仍会阻止实例启动。构造服务商时解析[实例凭据](design.md#服务商凭据)，目录请求由服务商自己认证。对话请求中 Craft 通过 `Serves<P>::headers(&self)` 取得认证头。模型携带目录中克隆出的服务商，两种请求共用同一份凭据。

### 模型目录的目标类型

[目录层](../src/catalog.rs)已实现 `Catalogs`、`Catalog<V>` 和 `Model<V>`。`CatalogProvider` 给参与目录加载的服务商绑定固定的 `ProviderId`，用于选择缓存文件和核对文件归属。服务商和协议保留各自的 Rust 类型。 `ProviderId`、`ProtocolId` 用于运行时选择，模型 ID 保留为字符串。

- Shiomi 共享各服务商的 `Catalog<V>`。目录持有服务商实例、上次成功更新时间和 `ModelInfo` 列表。条目保留原始 ID 及可选的名称、描述和发布时间。
- `Catalog<V>::resolve` 在本家目录中查找 ID，命中才构造 `Model<V>`。模型持有 ID 和实际的 `V`，克隆服务商时通过 `Arc<str>` 共享凭据。构造权限留在目录内，预设和缓存都不能直接反序列化成已校验的模型。
- `Craft` 持有 Shiomi 句柄和 `Engine`，继续负责 Launch 与工具循环。`Engine` 用枚举容纳不同的协议和模型组合。空会话选定模型后，Session 用同一个 Engine 创建 Craft 并生成 Program 的 Binding。未选模型时可通过 Shiomi 浏览设置，发送在创建工作线程前被拦截。

```rust
pub enum Engine {
    DeepSeekMessages(Messages, Model<DS>),
    DeepSeekChat(ChatCompletions, Model<DS>),
    AnthropicMessages(Messages, Model<Anthropic>),
    GoogleGenerate(GenerateContent, Model<Google>),
    OpenAIChat(ChatCompletions, Model<OpenAI>),
    OpenRouterChat(ChatCompletions, Model<OpenRouter>),
    XAIChat(ChatCompletions, Model<xAI>),
    XiaomiMessages(Messages, Model<Xiaomi>),
    XiaomiChat(ChatCompletions, Model<Xiaomi>),
}
```

枚举定义本身不会检查 `Serves<P>`。每个变体将协议与模型一起交给要求 `P: Protocol, V: Serves<P>` 的泛型请求函数，编译器在分派处检查组合。构造 Engine 时按服务商匹配可选协议，同时处理默认值和不支持的组合，无需另列 `PROTOCOLS`。只声明端点的 Responses 和 Interactions 暂不进入 Engine。

Session 持有当前推理等级。发送时捕获本轮参数，[Flight::fly](../src/flight.rs) 将等级写入 Launch，同轮所有 Burn 使用这份值。`Serves<P>` 通过 `fn reasoning(model: &Model<Self>, reasoning: Reasoning) -> Self::Reasoning` 映射推理意图，关联类型只要求 `Serialize`。适配器可按模型处理差异，也可复用已有转换。

## 从字节到一次 Burn

StreamBody 读取 SSE 数据行，把协议解析交给 extract。合法但不产出内容的行可以跳过；读到协议终止原因时记为正常结束；未给终止原因就遇到 EOF 则报告错误。一个 Chunk 可以带模型名和多个 Piece。Chunk 边界是一次更新的批次，不能用来判断一个文本块或工具调用是否已经完整。

Response 对同一批数据有两个读者：

- **前端要看正在发生什么。** 首次出现的模型名、思考概述、正文、工具调用起点和参数碎片产生 Delta。工具调用开始时就分配本地 identity，Response 按 index 记录它并在组装历史时复用。TUI 可在生成时展开已收到的参数。签名只保存在历史里。换段、换色由前端依据收到的内容决定。
- **会话要留下完整输出。** 每个 Piece 都按到达顺序保存。finish 时按 index 归组，组内顺序不变，再按元素顺序生成 Element。工具参数按原始字符串拼接，当前只在 Length 分支检查 JSON 是否被截断。签名保留在所属元素的 echo 中。

在内存测试里，同一 index 先收到工具名 read_file，再收到参数片段 '{"path":'。这时前端已经可以显示工具名，展开后能看到原始片段，Program 尚未提交本轮。直到收到 '"a.txt"}' 并完成组装，才有可以交给执行器的调用。完整的[五个 Chunk 样例](implementation.md#手动跑一次-response)展示了思考、签名和正文如何同时经过这条路径。

index 只在一次模型响应内定位输出元素。调用与执行结果通过本地 identity 配对；可选的协议 id 留给报文往返。这样同一响应即使连续调用两次同名工具，结果也有明确归属。

## 执行、前端和会话恢复

一次 Burn 按以下顺序经过两个线程。

1. 工作线程上的 Craft 接收完整响应，按输出顺序准备全部调用。已校验的参数和一次性闭包留在工作线程。
2. Craft 通过 Pilot 一次请求整批决定。Relay 向前端传递展示和决策所需的调用信息，包括完整原始参数和摘要。工作线程阻塞等待一次回复，前端继续处理按键和绘制。
3. Session 按会话覆盖和全局默认值判断是否需人工决定。TUI 按需进入[审批模式](design.md#批量审批)，提交时应用会话策略变更并回复整批决定。中止或退出时释放回复端，仅设置中止标志无法唤醒阻塞的接收操作。
4. Craft 按调用顺序执行。开始和完成是单向进度通知，前端按 identity 更新对应工具行。整批结果进入同一个 Burn，Craft 决定是否再次请求模型。Session 仍只在 Landed 时提交一次 Launch。

Session 收到批次后将会话的显式覆盖复制到 Batch.overrides，删除草稿中的条目即恢复继承。Batch.verdicts 按顺序收集准备成功的调用决定。全部可决定时 Session 自动提交，仍有待决定项时 OneShot 报错，TUI 保留草稿与回复端直至提交或中止。提交时用草稿替换会话覆盖，再唤醒工作线程。审批期间无法从管理页改动会话覆盖。

Session 持有 Program、执行器、运行状态和只读原因。store 的接口区分可继续的会话与绑定不匹配的只读会话。CLI 每次启动都新建内存会话，磁盘保存和恢复尚未实现。单次响应流的结束情况（Ending）、模型停止生成的原因（StopReason）、整轮落定的状态（Landing）和界面收到的增量（Delta）各有读者，例如长度限制无需伪装成一段正文。

## 编辑决定下一次请求看到什么

编辑 directive 会丢弃本轮旧轨迹和之后所有 Launch，用修订后的输入重新发起。编辑模型正文只修改选中的纯文本，截断该 Element 之后的输出以及后续 Burn 和 Launch。留下的元素保留原有签名，工具结果按 identity 随对应调用保留或移除。程序等待下一次用户输入。

删掉写文件的历史不会恢复文件。若文件已从 A 变成 B，下次工具读到的是 B，客户端不把删去的操作补写进模型上下文。具体规则见[可编辑会话设计](design.md)。

当前迁移进度和各类终止情况的处理见[实现笔记](implementation.md#现在接到哪里)。
