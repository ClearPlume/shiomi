# Shiomi：一条输入如何走完

项目为何保留这些会话边界、编辑后哪些内容进入下次请求，见[项目设计](design.md)。这里记录实现进度和可以手动推演的样例。

用户可以修改过去的输入，也可以修订模型说过的话。因此历史需要保留“一次用户输入”的边界，也要保留这一轮内每次模型响应的边界。

目标路径：前端把 directive 交给 Session；Craft 用已有 Program 和新的 Launch 构造请求。一次模型响应形成一个 Burn：模型说的话、思考概述和工具调用属于 output，工具执行结果或未执行的原因属于 results。若需要工具，结果随下一次请求发给模型，下一次响应形成下一个 Burn。一轮结束后将 Launch 纳入 Program。

## 现在接到哪里

当前已接通单次响应到 Launch 的收束。Craft::fly 发起请求，receive 在读取前后检查取消并转发 Delta。Response::finish 只接受已收到终止原因的响应，组装出带 stop 和空 results 的 Burn。Craft 负责补充结果、追加轨迹并结束任务。

| 输入或事件 | 当前轨迹和结束状态 |
| --- | --- |
| 纯文本正常结束 | 追加 Burn，Landing::Stop |
| Length 或 ContentFilter | 追加 Burn，分别以 Length 或 ContentFilter 结束，暂不自动续跑 |
| 用户取消 | 保留此前完成的 Burn，当前未完成响应不入历史，Landing::Aborted |
| 请求失败、断流或组装错误 | 保留此前完成的 Burn，当前响应不入历史，Landing::Failed |

当前仅处理一次模型响应。若 Stop 时还有待处理的工具调用，保留 Burn 并以 Failed 说明工具执行尚未接入，不请求审批、不伪造取消结果。Launch::pending_calls 只查看最后一个 Burn，按 identity 排除已有结果的调用。

以上收束行为由[内存流测试](../src/flight/tests.rs)覆盖。Session、Relay、OneShot 和 TUI 已接到 Fly。Messages、Chat Completions 和 Generate Content 已接通纯文本请求与流式响应。Responses 和 Interaction 仍只有服务商端点声明，不能用于构造 Craft。工具执行尚未接入。

## 收尾验证

在提交 `8b9c43a` 上，`cargo check --locked --all-targets` 通过，`cargo test --locked --all-targets` 共 65 项通过，20 项真实服务商测试默认忽略。验证分三层。

| 验证方式 | 覆盖内容 |
| --- | --- |
| [内存流](../src/flight/tests.rs) | 分块、同帧结束、长度限制、断流、中止和历史组装 |
| [模拟 Fly](../src/frontend/tests.rs) 和 [TUI 按键](../src/frontend/tui/tests.rs) | 历史截断、只读保护、失败后拦截发送、保留草稿、重试和编辑后续聊 |
| [本地 HTTP](../src/frontend/tests/http.rs) | 三种协议的请求 JSON、SSE 增量、本地历史和正文修订后的第二次请求 |

实际使用中观察到过 Google 返回 HTTP 402，错误内容为预付额度耗尽。该次请求只验证了失败路径。真实服务商成功返回正文以及编辑后继续对话，仍需另行验证。

## 纯文本协议如何读写历史

每个 Launch 先产生一条用户输入，每个 Burn 按顺序拼接正文元素，仅在拼接结果非空时生成一条模型消息。正在发起的 Launch 只有用户输入。思考概述保存在本地，沿用旧版的请求格式，不把思考拼入下一轮正文。

| 协议 | 系统提示 | 响应元素的边界 |
| --- | --- | --- |
| Messages | 顶层 system | 使用 content_block_delta 的 index，缺失时按相邻片段类型归组 |
| Chat Completions | messages 首条 system 消息 | 连续思考或连续正文各自归组 |
| Generate Content | systemInstruction | 按 parts 顺序处理，连续思考或连续正文各自归组 |

同一帧带有最后一段文字和终止原因时，协议通过 `Extracted::Final` 将两者一起交给 StreamBody。前端能收到最后一段，Response 也能在组装 Burn 时保留它。没有终止原因就断流仍然算失败。

本地 HTTP 测试使用本机回环地址和假凭据。若环境设置了 HTTP 代理，需要允许 127.0.0.1 直连。

当前 CLI 使用 DeepSeek Flash 和 Messages。配置 AGENT_NAME、PROMPT_PATH、PROMPT_FILES 和 DEEPSEEK_API_KEY 后，可以用 `cargo run --locked -- tui` 进入会话，或将输入通过管道交给 `cargo run --locked -- one-shot`。

ArgumentsInfo::describe 将工具名和参数拼成单行，例如 `read_file  path: src/main.rs; offset: 20; limit: 50`。超过 100 个字符时显示前 99 个字符和省略号，原参数保持不变。

## 从流式预览到历史

Session 每次只允许一个工作线程通过 Fly 读取 Program。Relay 依次传递 Delta 和结束事件。OneShot 等待事件并写入标准输出，TUI 在按键之间轮询。Ctrl+G 请求中止，实际停止时间取决于 Pilot 下一次检查，不能打断已经阻塞的同步读取。

- 收到 Landed 时，Session 追加一次已落定的 Launch，包括 Aborted 和 Failed。TUI 从 Program 重建可选行，未完成的预览随之消失。
- 最后一轮为 Failed 时，TUI 在 Agent 名下用红色 ✗ 显示错误。这一行不能作为模型正文编辑。直接发送会保留草稿，提示“上一轮请求失败，请先重试或编辑历史”。选中用户输入按 r 重试，或按 Enter 编辑。
- 收到 Grounded（例如缺少密钥）时没有 Launch 可以提交。若此前修改了用户输入，旧轨迹已在发起前截断。
- 只读会话和正在响应的会话不能发送、重发或编辑。TUI 按 Esc 选择，Enter 编辑，r 重发选中的用户输入。编辑正文后回到输入模式。

[模拟 Fly](../src/frontend/tests.rs) 记录收到的历史和本次输入。[TUI 测试](../src/frontend/tui/tests.rs) 用按键和内存终端核对编辑、重发和中止。

## 手动跑一次 Response

下面用内存测试构造五个 Chunk。当前三种纯文本协议不会产生其中的工具调用和签名。每行一个 Chunk，括号里的数字是输出元素的 index。

~~~text
1  (0) Reasoning("需要先")
2  (0) Reasoning("读取文件")，(0) Echo(签名)
3  (1) Text("我来检查。")，(2) ToolCallStart(id, "read_file")
4  (2) ToolCallDelta('{"path":')
5  (2) ToolCallDelta('"a.txt"}')
~~~

接收时把七个 Piece 按到达顺序追加进 Response.pieces。用于展示的增量另放入 pending；第二个 Chunk 的思考文字可以展示，签名只保存。即使一个 Chunk 没产生任何展示事件，流也没有因此结束。

finish 时按 index 归组，组内按到达顺序拼接，按元素顺序输出：

~~~text
0  Reasoning("需要先读取文件")，echo = 签名
1  Text("我来检查。")
2  ToolCall(read_file, arguments = {"path":"a.txt"})
~~~

第四个 Chunk 到达时参数还不是完整 JSON；组装时保留同一调用的完整参数字符串。这里的 index 只用于组装本次模型响应，与调用和执行结果之间的 identity 不同。

若第五个 Chunk 尚未到达就收到 Length，保留第四个 Chunk 中的原始参数。若 JSON 解析报告意外到达输入末尾，生成同一 identity 的 Outcome::IncompleteArguments。将来接入工具报文时还需把这条反馈编码到后续请求中。若连接直接断开且没有终止原因，则按断流处理。

## 编辑后的历史

- 改 directive：保留此前的 Launch，丢弃本轮旧轨迹和后续 Launch，以新 directive 重新发起。
- 改模型正文：只替换选中的 Content::Text 字符串。保留当前 Burn 的其他元素、所有 echo 和工具结果，删除后续 Burn 和 Launch，保留当前 Burn.stop，以 Landing::Stop 收束，不自动发送请求。
- 编辑历史不回滚工具副作用。删除一次写文件的记录之后，下次读到的仍是磁盘上的当前内容。

### 编辑正文时保留思考

假设同一个 Burn 的 output 如下，括号中为签名，results 中有 read_file 的结果 8080。

~~~text
思考 A (a) → 正文「我查下配置」→ 思考 B (b) → read_file (c) → 正文「待读取」
~~~

把「待读取」改成「已查到」，或把「我查下配置」改成「我查下日志」，都保留 A、B、签名 a、b、c、调用和结果 8080。

即使思考「我想看 A」紧挨着正文「看 A」，把正文改成「看 B」后，Program 和下一次 Fly 读到的历史仍保留原来的思考和签名。三种纯文本协议只将修订后的「看 B」作为这段回答发送给服务商。

## 工作笔记：认得类型，却想不起下一行怎么写

重写 Response 时，Chunk、Piece、Delta、Element 每个名字都认识，面对 pieces 字段却想不起当时打算存什么，也说不出究竟缺了哪条信息。看到上面五个 Chunk 后，原来的决定一下子回来了：“先追加，结束时再按 index 拼。”没有学到一个新类型；具体输入让原本分散的关系重新串成了一次可以在脑中运行的过程。

下次遇到同样的停顿，不用等程序能运行，也不用先说清自己不知道什么。挑停住的那一行，写一份具体输入；再补一个必须和前一片拼起来的片段，记下每一步保存什么、显示什么、最终留下什么。把能唤回设计的那个例子留在这里。
