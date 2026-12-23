# 接手 shiomi

Shiomi 是作者自用的 Rust 个人 AI Agent 运行时。一个实例运行一个 Agent，可跨会话共享工作区、工具和设置。保留可编辑的对话历史和工具执行记录。

## 开始工作前

- 先用 `git status --short --branch` 检查工作区。依次阅读 [架构](docs/architecture.md)、[设计](docs/design.md) 和 [实现笔记](docs/implementation.md)，再沿本次任务的调用链核对源码和测试。文档中的进度可能滞后，遇到设计与实现不一致时，指出具体差异并结合最新决定判断。
- **不要移动、覆盖或删除 `personal-snapshot-20261218`。** 它标记了作者独立完成的开发快照 `75d1304efe6269473d97384b99f97f0f804c00a3`。作者希望随时能从这里继续亲手开发。

## 当前阶段（目标变更时更新本节）

OneShot 已用 DeepSeek Flash、Messages 和 `get_time` 完成真实调用与结果回传。全局工具与 TOML 权限、审批草稿和 Craft 多步循环已接入。默认 Ask，管道输入结束后若需人工决定则整批不执行并报错退出。参见[验证和复跑](docs/implementation.md#现在接到哪里)。

TUI 已接入[批量审批](docs/design.md#批量审批)和[工具管理](docs/design.md#工具管理与状态栏)。作者已用 DeepSeek Flash 实测 `get_time` 按策略自动执行、手动拒绝并回传附言，见[TUI 操作与验证](docs/implementation.md#tui-操作与验证)。

已接入[实例配置与系统指令](docs/design.md#实例配置与系统指令)。`home` 默认是 `~/.shiomi`，可由 `--home` 指定，不另设 workspace。Agent 身份由 `system/AGENTS.md` 描述，运行时不读取或推断名称。每次 Launch 开始时，Craft 从 Shiomi 获取本轮系统指令，先加载 `system/AGENTS.md`，再按 `[system].files` 的顺序拼接其余指令。入口缺失时自动创建，已有文件即使为空也保留。同一轮的所有 Burn 共用这份指令。Program 不保存指令或引用，续聊、重试和编辑重发均重新加载。

TUI `/system` 已支持查看、启用、禁用和排序，保存时保留工具设置。见[操作说明](docs/implementation.md#实例配置与系统指令验收)。

已接入[环境快照与会话工作区](docs/design.md#环境快照与会话工作区)。会话 `cwd` 默认等于 `home`，可用 `--cwd` 指定。每个 Launch 保存完整快照，协议按首轮和变化点用 user 角色提供。TUI 选择模式按 e 查看，默认隐藏、不可编辑。暂不提供 `get_environment`、`pwd`、`cd`。

CLI 已注册 `get_time` 和[九个文件工具](docs/design.md#文件工具)，TUI 已按[工具记录的视觉层次](docs/design.md#工具记录的视觉层次)调整。本地 Messages 回环已验证文件操作和编辑续聊，作者已用 DeepSeek Flash 实测取时、写入、读回、删除，逐步检查磁盘变化，并验证工具行展开和收起。相对路径统一按本轮 `cwd` 解析，`home` 沿用普通目录的审批规则。作者也已实测 Allow 策略下的相对路径文件操作。

Chat Completions 和 Generate Content 已接入工具声明、流式调用组装和结果回传，复用现有审批与执行循环。本地 HTTP 回环已验证同名多调用、拒绝附言和编辑续聊，作者已确认 Chat Completions，并用 Google Generate Content 跑通取时、写入、读回和删除。Responses 和 Google Interactions 仍仅声明端点，接入时需验证编辑后能从保留的历史重建请求。Shell 和 MCP 暂不接入。

[模型目录与预设](docs/design.md#模型目录与预设)已完成七家列表实测与 `Provider::models`。各家自行认证、解析和翻页，只交付完整的 `Vec<ModelInfo>`。[Preflight](src/app/preflight.rs) 已接入 TUI 和 OneShot，启动时读取实例配置、准备指令入口、并行加载[目录与缓存](src/catalog.rs)。`[providers.<provider>].api_key` 支持明文和 `$变量名`，省略或留空时不读取环境变量，视为未配置。服务商持有解析后的凭据，保存设置时保留原始配置。

[Engine](src/engine.rs) 已接入九种服务商与协议组合，Craft 按目录模型发起请求，Session 在发送时将推理等级写入 Launch。Preflight 等全部目录返回后逐项校验预设。CLI 按 `default_preset` 选择，推理等级依次取显式位置参数、预设配置、`Default`。没有可用默认预设时，OneShot 在读 stdin 前报错退出，TUI 可用 `/model` 或 `/preset` 完成新会话选型后再发送。TUI 已支持 [`/think`](docs/design.md#会话推理等级) 切换当前会话的推理等级。选型入口、刷新和重读见[验收步骤](docs/implementation.md#新会话选型验收)。已有历史的会话切换模型暂缓。

后续待办见[工具阶段之后](docs/implementation.md#工具阶段之后)。TUI 执行过程整体折叠和多行文本编辑的光标移动仅记录为待办，暂不讨论设计或实施。后续讨论日志与请求排查，并规划会话持久化。分享导出初步考虑 TXT 和 JSON，恢复旧会话继续对话留待后续。

作者在本机整理了协议资料快照，位于 `%USERPROFILE%\Documents\证道拾遗\协议参考\2026-10-04`，不在仓库内。到具体协议实现时再按协议和主题查阅，注意区分快照日期与当前协议版本。

## 修改时保留的语义

- 模型、服务商和协议各有独立身份。由 `Catalog<V>` 解析出 `Model<V>`，`Engine` 分派给受 `V: Serves<P>` 和 `P: Protocol` 约束的泛型函数。`Reasoning` 表达用户意图，具体映射可以因服务商、协议和模型而异。
- 沿用航天命名。`Craft` 控制执行，`Program` 保存历史，`Pilot` 提供交互和决策。一次用户输入发起一个 `Launch`，可包含多个 `Burn`。每个 `Burn` 保存一次模型响应及其后的工具结果，可包含多个调用。
- `Chunk` 是一次协议更新，`Piece` 是输出碎片，`Delta` 是前端可见增量，`Element` 是进入历史的完整元素，`Echo` 是附属于具体元素的协议往返数据。区分响应内组装位置 `index`、本地调用与结果的关联身份 `identity` 和协议调用标识 `id`。
- 仅当最后一轮为 `Landing::Failed` 时，因结束状态拦截直接发送，保留草稿并允许重试或编辑。`Aborted`、`Length`、`ContentFilter` 和 `Stop` 均允许续聊。
- Shiomi 全局共享工具集合。启用状态仅全局可设，默认启用。全局策略 Ask / Allow，默认 Ask。会话按工具可选覆盖策略，缺省继承。`/tools` 展示启用、全局策略、会话策略，运行中只读。全局修改先写 TOML 再更新内存。审批中分开修改本次决定和会话策略草稿，统一提交，不写全局配置。
- 同一 Burn 先准备全部调用，整批审批并统一提交，再按输出顺序串行执行。每个调用恰有一个配对结果。提交前中止丢弃草稿，提交后中止保留授权和拒绝，等当前工具返回，取消尚未执行的获准调用。
- `Length` 和 `ContentFilter` 下仍处理调用。每轮最多 20 个 Burn，准备发起第 21 次请求时才暂停。
- 编辑用户输入时保留此前各轮，丢弃本轮旧轨迹和后续各轮，用修改后的输入重新发起。
- 编辑模型正文时只修改选中的纯文本，保留当前 `Burn` 的全部思考、工具调用、结果和各元素的签名。截断之后的 `Burn` 和 `Launch`，等待用户继续输入。
- 编辑只改变历史。不要回滚外部副作用，也不要通过隐藏记忆、修复提示或自动补叙把已删经历带回模型上下文。

## 协作与验证

- 在已确定的目标内，自主处理实现细节、验证和本地提交，按独立工作单元组织提交。遇到影响产品策略的未决问题时，用具体输入和预期结果与作者讨论。作者明确想自己写的部分留给他。
- 增加抽象、依赖或异常处理前，说明它解决的实际问题、发生条件和收益。对设计有异议时给出反例。
- 分小步验证，尽量把样例写成测试。流式场景分别检查界面看到了什么、历史留下了什么、下一次请求带上了什么。改动前后可用 `cargo check --locked --all-targets` 对照编译情况。若已有断点阻碍测试，说明实际验证范围。
