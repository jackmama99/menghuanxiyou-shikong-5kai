# 无极 3.0 Rust AI-first 全量迁移清单

## 1. 范围与证据

本清单记录 Rust 重写的迁移边界和验收顺序。当前默认先做单窗口，五路调度等一路验收后再逐步启用。

- `work/wuji30/src` 是阶段二 C# 重写版，已有窗口管理、Reader 通道、有限重试、活动列表参加和师门全流程。
- `work/wuji30/optimized_refactor/DreamTile` 是功能最完整的 C# 优化版，包含单人日常、五开编排、问答、帮派、队伍、副本、日志和恢复能力。
- `work/wuji30/rust_rewrite` 是当前 Rust AI-first 工程。现有 `ai.rs`、`engine.rs`、`layout.rs`、`screen.rs`、`tasks.rs`、`single_tasks.rs`、`daily_tasks.rs`、`ghost_escort.rs`、`dungeon_tasks.rs`、`party_tasks.rs`、`native_tasks.rs`、`journal.rs`、`native.rs`、`reader.rs`、`slot_io.rs`、`gui.rs` 和五路 `coordinator.rs`。Win32 后台输入、Reader 协议、AI 外部适配器、一路面板、JSONL 日志、三路 OCR 门控和五路调度已接入。师门、宝图、捉鬼、普通运镖、低风险日常、秘境基础路径、普通副本基础路径、队伍安全释放和 Native 活动入口已有单窗口状态机，复杂队伍编排和其他高风险分支仍按下面的迁移卡推进。

状态含义如下。

- **已在 Rust 骨架** 表示有可复用的类型或安全边界，但不代表真实窗口可用。
- **部分迁移** 表示 C# 的一个简化路径已经存在，完整优化版仍未迁入。
- **待迁移** 表示尚无 Rust 实现。
- **只读或人工** 表示应先保留安全停手行为，不应为了“全量”而自动执行付费、交易、答题不确定分支或队伍破坏动作。

## 2. 当前基线映射

| C# 基线 | 关键职责 | Rust 现状 | 迁移判断 |
|---|---|---|---|
| `src/Native.cs` | 枚举 `mygame_x64r.exe`、客户区坐标、4:3 排布、后台点击、后台快捷键 | `native.rs` 已有 Win32 FFI、标题/进程筛选、客户区校验、PostMessage 和非 Windows 安全返回 | 已迁移，待真实五窗验收 |
| `src/Tile.cs` | 2+3 五开排布和尺寸校验 | `layout.rs` 已有等价算法 | 已在 Rust 骨架，需加入真实 `SetWindowPos` 验收 |
| `src/Screen.cs` | Reader JSON 的 `Tag/Words/Cells`、文字查找、指纹 | `screen.rs` 已有 Serde 模型、查找和指纹 | 已在 Rust 骨架，需补字段兼容测试 |
| `src/ReaderClient.cs` | `READY`、`SCENE`、`FRAME/WAIT/BLOCK`、`D`、`RELEASE` 协议，单通道锁和取消 | `reader.rs` 已有独立 stdout 线程、有限回包、协议解析、PNG base64 和退出回收 | 已迁移基础协议，待真实 Reader 回放和重启退避 |
| `src/Engine.cs` | `Move`、`Task`、`SlotIo`、点击后文字变化确认、同点最多三次、超时停止 | `engine.rs` 已实现主要逻辑 | 已在 Rust 骨架，需让 IO 错误、期望条件和动作审计可持久化 |
| `src/DemoTasks.cs` | 真实槽位 IO、最多三路识屏并发、打开活动演示 | `slot_io.rs` 已把 GameWindow 和 Reader 接入 `SlotIo`，`tasks.rs` 有规则版打开活动与活动参加 | 部分迁移，待三路识屏上限与实机回放 |
| `src/ActivityList.cs` | 活动入口、列表行匹配、参加按钮几何、宝图/三界/科举/捉鬼别名 | `ActivityJoinTask` 有简化别名匹配，宝图/捉鬼/运镖模块做同一行配对 | 部分迁移，必须补滚动复核 |
| `src/MasterTask.cs` | 师门面板、去完成/选择卡、对话、战斗等待、结算、受限 ESC 收尾 | `tasks.rs` 已有一路基础师门状态机，覆盖领取、去完成、自动选项、受限任务物品购买/上交、奖励确认和结束。复杂对话、战斗和不确定分支会停手 | P0 一路已具备离线闭环，待真实账号逐阶段验收 |
| `src/MainForm.cs` | 单号和五开按钮、槽位状态、停止/关闭、日志框、Dashboard 启动 | `main.rs` 默认 `--run-ai` 一路，`--run-five-ai` 显式五路，`gui.rs` 是一路原生面板 | P1，先验收一路再扩展五路 UI |
| `src/DashboardLauncher.cs` | 启动本地只读中控台 | Rust 已有 JSONL 槽位回执、一路面板和窗口扫描，完整只读 Dashboard 尚未迁移 | P2，沿用现有 Python 面板或以 Rust 只读服务替代 |

## 3. 迁移顺序

### P0 运行底座

1. **原生窗口输入和句柄管理**。实现窗口发现、客户区取值、4:3 校验、坐标映射、后台 `PostMessage` 点击、`Alt/Ctrl/Shift` 组合键、窗口失效和最小化错误。输入必须保持不抢前台的约束。
2. **Reader 客户端**。先实现 C# `ReaderClient` 的最小协议，再扩展 optimized `LocalReader` 的取消、超时、重启退避和 `SCENE D/S/K`、`VIEW`、`WATCH`、`P/M` 模式。每个槽位一条通道，识屏并发上限默认三路。
3. **Screen/Page 兼容层**。保留 `Tag`、`Words`、置信度、坐标、`Cells` 和宝图状态字段。为 optimized `Page` 的派生状态建立 Rust 只读投影，禁止任务模块直接解析原始 JSON 的散乱字符串。
4. **动作安全层**。把 `Move`、期望条件、同指纹重试、单步 3.5 秒和任务总时限固化。AI 只可产生五种动作，动作前必须通过任务状态和安全门，动作后必须看到文字状态变化。
5. **日志、运行回执和停止**。先提供结构化事件、槽位标识、动作名、原因、Reader 错误、停止原因和未核实原因。日志写入必须脱离 UI 线程，关闭时排空队列。

### P1 用户指定任务

1. 活动列表通用层和师门任务完整路径。
2. 宝图任务的接取、地图移动、普通藏宝图使用、战斗等待、余图核对和未核实停手。
3. 三界奇缘与科举乡试的题面识别、题库优先、模型兜底、题目不清停手、结算关闭。
4. 捉鬼队长路径与每轮回执。先做单队长和只读跟随，再做五开队伍编排与双倍断点。
5. 运镖的只读次数核对、普通镖选择、押金确认、运镖中等待、完成回执。高级镖、储备不足和任何支付冲突都必须停手。
6. 快捷键和 ESC 受限收尾。快捷键动作要进入统一动作审计，ESC 只能在 OCR 同时确认结束、结算或奖励页时发送。

### P2 全量功能

1. 帮派签到、分红和帮派任务，趣闻鉴赏，百草谷，刮刮乐，活跃领奖和日常盘点。
2. 秘境降妖、三本挑战、五本挑战、月宫组队、混队捉鬼、自动退队和队伍释放。
3. 进度断点、角色回执、重连、经验路径学习、教学模式、模型咨询、Popup 安全过滤和只读项目中控台。
4. 其余 Native 活动和外部 Maa/native worker。每个活动必须逐项离线场景测试和真实设备复核，不能把旧版结果直接视为 Rust 已完成。

## 4. 五个重点任务迁移卡

### 4.1 活动列表

**C# 来源**

- `src/ActivityList.cs` 的 `ActivityJoinTask` 和 `src/DemoTasks.cs` 的 `OpenActivityTask`。
- optimized `DailyPlan.cs` 的 `ActivitySearch`、`Activity`、列表滚动和完成标记。
- `ActivityReview.cs`、`ActivityScore.cs`、`MaaRules.cs` 负责活动标题、次数和按钮可信度。

**现状**

Rust `tasks.rs` 可以从地图点击“活动”，并按少量别名找“参加”。没有左右列行配对、活动分页、次数与完成章冲突处理、活动推荐面板收起、两帧确认和活动审计。

**Rust 目标**

建立 `activity` 模块，把活动行抽象成标题、次数、状态、参加按钮和坐标锚点。活动入口、日常栏目、滚动、行级按钮和关闭列表都要通过 `Move` 与期望条件表达。未知或冲突行返回 `Fail`。

**验收**

- MAP → LIST 的文字确认。
- 左右两列同名标题只能绑定同一行附近的“参加”。
- “次数满”“已完成”“未开启”“识别冲突”不会误点参加。
- 列表在底部时最多有限滚动，重复画面返回未核实。
- 宝图、三界、科举、捉鬼、运镖的别名均有离线 JSON 测试。

### 4.2 师门任务

**C# 来源**

- `src/MasterTask.cs` 已迁移活动→参加→师门面板→对话→战斗等待→结算→关闭页面的最小完整路径。
- optimized `MasterFlow.cs`、`MasterReceipt.cs`、`HandIn.cs`、`TaskPurchase.cs`、`SceneLesson.cs`、`TeachingFeedback.cs`、`TeachingHistory.cs` 扩展了自动购买、普通装备交付、任务栏进度、教学和回执。
- optimized `DailyPlan.cs` 的 `MasterAction`、`Map`、`Modal`、`Applied` 负责调度和状态落盘。

**现状**

Rust 没有师门任务类型。C# 阶段二明确停手的问答和任务物品分支不能被 AI 自由发挥。

**Rust 目标**

先逐字迁移 `MasterTask` 的安全路径，再分层接入 `MasterReceipt` 的双帧回执。补购和交物品作为独立策略，只有任务名、物品、数量、价格和确认按钮全部核实才允许动作，否则停手。教学记忆和模型建议只记录，不直接执行。

**验收**

- `去完成`、`继续任务` 和优先级卡选择行为与 C# 一致，集物卡默认停手。
- 活动列表出现 `次数10/10` 或结算弹窗都只能在确认后完成。
- 结算弹窗先点确定，再关闭师门页和活动页，最后确认回到 MAP。
- 问答、交物品、价格不清、页面冲突都返回“未核实”。

### 4.3 宝图

**C# 来源**

- optimized `DigSession.cs` 是主状态机，包含普通藏宝图识别、快捷挖图卡、战斗和余图检查。
- `IndependentDig.cs` 处理抽奖券或遮挡卡片的独立识别。
- `TemporaryBag.cs`、`TemporaryReturn.cs`、`BagProof.cs`、`BagSortSession.cs`、`MapIcon.cs`、`Review28.cs` 提供背包、返回地图、物品证明、排序和恢复。
- `DailyPlan.cs` 的 `Treasure`、`Dig`、`Map`、`Modal` 接入队列。

**现状**

Rust 只有 `Screen` 中的宝图字段，没有宝图任务状态机。

**Rust 目标**

拆为接取、地图移动、快捷卡确认、背包扫描、普通图详情、使用、战斗等待、余图证明八个状态。所有“使用”“丢弃”“购买”“支付”按钮都要求物品类型和风险词白名单通过。自动寻路只等待，不猜坐标。

**验收**

- 普通藏宝图和高级、特殊、抽奖券不会混淆。
- 右下角快捷卡必须看到“藏宝图”和“使用”同屏，且确认上一张已消失后才允许下一张。
- 背包翻页有限次数，重复画面返回未核实。
- 战斗、弹窗、地图卡遮挡时不重复使用。
- 余图未核实只能记录并停止，不能标记完成。

### 4.4 三界奇缘与科举乡试

**C# 来源**

- optimized `IndependentQuiz.cs`、`QuizRun.cs`、`QuizJob.cs`、`QuizScan.cs`、`QuizAnswers.cs`、`QuizRefresh.cs`、`QuizReread.cs`、`QuizPeers.cs`。
- `CardBank.cs` 读取 `三界奇缘.txt` 题库并根据选项选择。
- `DeepSeekApi.cs`、`CloudHints.cs`、`ModelConfig.cs`、`ModelCenter22.cs`、`ModelDialog.cs`、`ModelPilot.cs` 提供受限模型建议和本地记录。
- `DailyPlan.cs` 区分 `Mode = S` 与 `Mode = K`，并定义开放时段和结算页。

**现状**

Rust `AiTask` 能把当前 `Screen` 发给外部命令适配器，但没有题面状态、答案校验、题库、S/K 模式、结算和跨题进度。

**Rust 目标**

先实现本地题库和题面结构化，再把 AI 作为候选答案提供者。模型只能返回一个选项或 `fail`，Rust 必须核对选项仍在原位、题目没有变化、模式和轮次一致。DeepSeek 或其他网关只做可选适配器，密钥不进入日志和任务状态。

**验收**

- 三界多轮题和科举第十题的结算分别有离线回放。
- 题面缺字、选项数不符、答案不唯一、模型超时都停手。
- 只有题面和选项稳定两帧后才允许点击。
- `SRESULT` 或等价结算页确认后关闭，并回到 MAP 或活动页再标记完成。
- 题目内容、账号标识和模型请求脱敏，不写入运行日志。

### 4.5 捉鬼

**C# 来源**

- optimized `GhostSession.cs`、`GhostControl.cs`、`GhostOpening.cs`、`GhostSeek.cs`、`GhostDouble.cs`。
- `GhostBrief.cs` 负责钟馗对白和目标行识别，`MgGhost28.cs` 是部分原生识别补充。
- `DailyPlan.cs`、`WindowBatch.cs`、`DirectorPlan.cs`、`TeamRelease.cs` 接入队伍和五开回执。

**现状**

Rust 只有活动列表的“捉鬼任务”参加别名，没有轮次、队长、钟馗对话、任务栏、续轮和回城回执。

**Rust 目标**

先做单号队长模式。状态必须区分活动参加、钟馗交代、领取、自动寻路、战斗、`1/10` 到 `10/10`、续轮确认和停捉鬼回城。队员跟随和双倍只在队长路径通过实测后接入。

**验收**

- 参加后未看到唯一队伍和钟馗任务栏时不得再次开活动。
- 每轮只计一次，重复帧和旧任务栏不增加轮数。
- 续轮弹窗必须按“继续捉鬼”或“停捉鬼”核对，达到目标时不再接取。
- 队员仅跟随，不拥有接取或结算权限。
- 回城和结算未核实时记录断点并停止，不自动补接。

### 4.6 运镖

**C# 来源**

- optimized `GuardEntry.cs` 先只读核对活动列表和本号次数。
- `GuardRoute.cs` 负责普通镖选择、押金、运镖过程、回城和完成状态。
- `GuardReceipt.cs` 负责次数、完成章、弹窗和两次关闭复核。
- `SceneLesson.cs`、`SceneMemory.cs`、`TeachingFeedback.cs` 只提供教学提示和人工核对说明。

**现状**

Rust 仅能点击活动列表里的“运镖”参加入口，不会读 `0/3`、选择普通镖或核对押金。

**Rust 目标**

默认走“只读次数 → 选普通镖 → 核对押金 → 等待运镖 → 核对完成 → 回到地图”的有限状态机。高级镖、支付、充值、储备不足、验证码、队伍冲突和次数回退都必须 `Fail`。不允许把“看到完成章”直接当回执，至少要有列表关闭和返回状态复核。

**验收**

- 只接普通镖，普通镖次数仅在同一列、同一行且两帧一致时有效。
- 押金金额、普通镖按钮和确定按钮均需同屏核对。
- 运镖中只等待移动和战斗，不重复点击押送。
- `3/3`、绿色完成章、关闭活动、回到无对话地图需要形成完整回执。
- 任何次数回退或关闭未核实都不能推进队列。

## 5. 快捷键、ESC、日志与 Reader

### 快捷键和 ESC

| 来源 | 已有能力 | Rust 要求 |
|---|---|---|
| `src/Native.cs` `Shortcut` | `PostMessageW` 发送 `Alt/Ctrl/Shift + VK`，不激活窗口 | 在 `native.rs` 提供等价 FFI，并检查句柄存活和按键释放 |
| `src/Engine.cs` `Move.Shortcut` | 快捷键与点击共用动作、重试和日志 | `Move::Shortcut` 已有，需在真实 IO 和审计中接通 |
| `src/MasterTask.cs` `IsEndScreen` | 只有 OCR 同时看到完成、结算、奖励等文字才发 `ESC` | 建立通用 `EndScreenGuard`。普通 MAP、FIGHT、任务面板禁止 ESC |
| `optimized_refactor/JadeDirector.cs` | ESC 关闭 Rust 未来的桌面面板只是 UI 行为 | 与游戏窗口 ESC 分开，不能复用同一个快捷键权限 |

当前 C# 重写版记录的常用后台按键有 Alt+W、Alt+S、Alt+Q、Alt+A、Alt+T、Alt+D、Alt+G、Alt+E、Alt+R、Alt+Z、Alt+C、Alt+U。Rust 适配器应使用配置表和安全白名单，不让模型任意发送按键码。

### 日志、运行回执和恢复

| 来源 | 内容 | Rust 迁移目标 |
|---|---|---|
| `src/MainForm.cs` `Log` | 时间戳、UI 文本、`%LOCALAPPDATA%\\Wuji30\\run.log` | 结构化事件加兼容文本输出，避免 UI 线程直接写盘 |
| `optimized_refactor/RunLogSink.cs` | 队列、350ms 批量刷新、`run.log`/`trace.log`、1MB/4MB 轮转、关闭排空 | P0 直接复刻语义，路径改为 Rust 产品目录或配置目录 |
| `optimized_refactor/RunJournal22.cs` | 任务名白名单、卡点摘要、按槽位查日志、脱敏提示 | P1 实现 JSONL journal 和人类可读摘要 |
| `optimized_refactor/RunDiagnostics.cs`、`QueueWatch.cs` | 任务进度、Reader 状态、队列健康和卡点诊断 | 作为每槽位健康检查和未核实原因的一部分 |
| `CheckpointStore.cs`、`AutopilotCheckpoint.cs`、`DirectorData.cs`、`DirectorPlan.cs` | 任务票据、角色回执、待核实、重连和续跑 | P2。回执字段先在 P0 设计，避免以后破坏格式 |

日志禁止写入密码、验证码、API key、支付信息、完整题面中的账号标识和带权限的 URL。AI 原因可以记录，原始模型请求应在脱敏后保存。

### Reader 迁移卡

**C# 来源**

- `src/ReaderClient.cs` 是最小 `READY → SCENE → FRAME/WAIT/BLOCK → D → RELEASE` 客户端。
- optimized `LocalReader.cs` 增加 Reader 启动退避、`IndependentRuntime/route_reader.py` 快速路径、`VIEW`、`WATCH`、`M/P`、`D/S/K` 图片模式和取消回调。
- optimized `QuizScan.cs` 负责五路 Reader 的启动、采样、刷新、释放和 `ReaderMs` 记录。

**Rust 目标**

新增 `reader.rs` 与 `slot.rs`。Reader 进程必须独占 stdin/stdout 通道，读取和写入都设超时，取消后杀掉子进程并退避重启。每个槽位拥有自己的 Reader，识屏并发受全局门控。`WAIT` 和 `BLOCK` 不是成功画面，不能驱动点击。Reader 延迟、刷新原因和释放结果都进入日志。

**验收**

- 协议回放覆盖 READY、BOM、FRAME 尺寸不符、WAIT、BLOCK、ERROR、EOF、超时和 RELEASE。
- 单槽位 Reader 重启不影响其他四个槽位。
- 五路任务并发时最多三路识屏，超过五秒返回明确拥塞错误。
- 取消、窗口关闭、程序退出都能回收 Reader 子进程。

## 6. optimized_refactor 全量模块清单

下表按职责列出优化版所有主要源文件。文件名是迁移追踪键，实际 Rust 模块可以重新分层，不要求一文件一模块。

### 运行底座、窗口、Reader、动作和 UI

| 模块组 | 文件 | 优先级 | 说明 |
|---|---|---:|---|
| 窗口与排布 | `Game.cs`, `Win.cs`, `WindowBatch.cs`, `WindowHealth.cs`, `WindowProbe.cs`, `WindowRegistry.cs`, `Layout.cs`, `LayoutPreference.cs`, `Placement.cs`, `Rect.cs`, `Tiler.cs` | P0 | 窗口发现、健康、客户区、排布和窗口顺序 |
| 输入与动作 | `Move.cs`, `NativeRuns.cs`, `NativeTask.cs`, `NativeSmoke.cs`, `SafetyGate.cs`, `SafetyDecision.cs`, `RuntimeCheck.cs` | P0 | 动作模型、安全门、外部 worker 边界 |
| Reader 与识别 | `LocalReader.cs`, `QuizScan.cs`, `QuizRun.cs`, `QuizJob.cs`, `Word.cs`, `Page.cs`, `Signal.cs`, `MonitorInfo.cs` | P0 | OCR 协议、画面模型、采样和信号 |
| 主流程与面板 | `Program.cs`, `PanelWindow.cs`, `PanelWindow.Independent.cs`, `JadeDirector.cs`, `JadePanel.cs`, `JadeMenu.cs`, `JadeForms.cs`, `JadeReadout.cs`, `JadeFinish.cs`, `JadeArt.cs`, `JadeGlyph.cs`, `JadeLong27.cs`, `OptionsDesk22.cs`, `Overlay407.cs`, `AssistView.cs` | P1 | 任务面板、设置、只读反馈和视觉层 |
| 日志与诊断 | `RunLogSink.cs`, `RunJournal22.cs`, `RunDiagnostics.cs`, `QueueWatch.cs`, `CheckpointStore.cs`, `Recovery.cs`, `Review28.cs`, `SoloSmoke.cs`, `QuickAudit.cs`, `AuditCheck.cs` | P0/P1 | 先日志和回执，再做离线审计和诊断界面 |

### 调度、AI、教学和数据

| 模块组 | 文件 | 优先级 | 说明 |
|---|---|---:|---|
| 日程与指挥 | `DailyPlan.cs`, `DailyStart.cs`, `CommandBrain.cs`, `CommandTransfer.cs`, `DirectorData.cs`, `DirectorPlan.cs`, `DirectorReconnect.cs`, `DirectorRecovery.cs`, `AutopilotController.cs`, `AutopilotPolicy.cs`, `AutopilotCheckpoint.cs`, `AutopilotStage.cs`, `AutopilotTaskRecord.cs` | P1/P2 | 任务队列、开放时段、五开计划、续跑和恢复 |
| AI 与模型 | `DeepSeekApi.cs`, `CloudHints.cs`, `ModelConfig.cs`, `ModelCenter22.cs`, `ModelDialog.cs`, `ModelPilot.cs`, `BackgroundQuestion.cs`, `PopupBook.cs`, `PopupController.cs`, `PopupPolicy.cs`, `PopupProof.cs`, `PopupSession.cs`, `PopupTransport.cs`, `PopupView.cs` | P1/P2 | 题目建议和画面咨询，必须保持安全过滤与不自动执行 |
| 教学与经验 | `SceneLesson.cs`, `SceneMemory.cs`, `TeachingFeedback.cs`, `TeachingHistory.cs`, `Hint.cs`, `Candidate.cs`, `PilotCandidate.cs`, `PilotFrame.cs`, `PilotLoop.cs`, `PilotOutcome.cs`, `PilotRunResult.cs`, `PilotStepRecord.cs`, `FeatureLights.cs` | P2 | 只读教学、步骤复用和功能灯状态 |
| 数据与角色 | `DeskData.cs`, `Hero.cs`, `Balance.cs`, `PersonalBudget.cs`, `RoleBatch.cs`, `Progress.cs`, `RoundReceipt.cs`, `PlanShelf22.cs` | P1/P2 | 角色识别、预算、进度和方案保存 |

### 活动和任务

| 活动 | 文件 | 优先级 | 当前 Rust 状态 |
|---|---|---:|---|
| 通用活动列表 | `DailyPlan.cs`, `ActivityReview.cs`, `ActivityScore.cs`, `MaaRules.cs`, `Progress.cs` | P0 | `ActivityJoinTask` 仅是简化版 |
| 师门 | `MasterFlow.cs`, `MasterReceipt.cs`, `HandIn.cs`, `TaskPurchase.cs`, `DailyPlan.cs`, `SceneLesson.cs`, `TeachingFeedback.cs`, `TeachingHistory.cs` | P1 | Rust `tasks.rs` 已有一路基础路径，复杂对话和战斗分支停手 |
| 宝图 | `DigSession.cs`, `IndependentDig.cs`, `TemporaryBag.cs`, `TemporaryReturn.cs`, `BagProof.cs`, `BagSortSession.cs`, `MapIcon.cs`, `Review28.cs`, `DailyPlan.cs` | P1 | 仅有 Screen 字段 |
| 三界奇缘 | `IndependentQuiz.cs`, `QuizRun.cs`, `QuizJob.cs`, `QuizScan.cs`, `QuizAnswers.cs`, `QuizRefresh.cs`, `QuizReread.cs`, `QuizPeers.cs`, `CardBank.cs`, `DeepSeekApi.cs`, `CloudHints.cs`, `DailyPlan.cs` | P1 | 只有通用 `AiTask` |
| 科举乡试 | 与三界共用问答组，另受 `DailyPlan.cs` 的 K 模式和开放时段控制 | P1 | 只有活动入口别名 |
| 捉鬼 | `GhostSession.cs`, `GhostControl.cs`, `GhostOpening.cs`, `GhostSeek.cs`, `GhostDouble.cs`, `GhostBrief.cs`, `MgGhost28.cs`, `DailyPlan.cs`, `TeamRelease.cs`, `DirectorPlan.cs` | P1 | `ghost_escort.rs` 已有一路轮次和续轮基础状态机 |
| 运镖 | `GuardEntry.cs`, `GuardRoute.cs`, `GuardReceipt.cs`, `SceneLesson.cs`, `SceneMemory.cs`, `TeachingFeedback.cs`, `DailyPlan.cs` | P1 | `ghost_escort.rs` 已有普通镖基础状态机，押金和高级镖停手 |
| 帮派签到 | `GuildSession.cs`, `GuildReceipt.cs`, `GuildTab.cs`, `GuildView.cs`, `NewsGuard.cs`, `NewsSession.cs`, `NewsView.cs` | P2 | `daily_tasks.rs` 已有签到和结果核对基础路径 |
| 帮派任务与百草谷 | `HerbSession.cs`, `HerbTree.cs`, `GuildSession.cs`, `GuildReceipt.cs`, `NativeTask.cs`, `NativeRuns.cs` | P2 | 百草谷已有低风险基础路径，完整帮派任务待迁移 |
| 趣闻鉴赏 | `NewsGuard.cs`, `NewsSession.cs`, `NewsView.cs`, `FinalSweep.cs` | P2 | `daily_tasks.rs` 已有入口，点赞/关注/公开动作停手 |
| 活跃领奖与日常盘点 | `LotteryBar.cs`, `ActivityReview.cs`, `DailyPlan.cs`, `QuickAudit.cs`, `RoundReceipt.cs` | P2 | `daily_tasks.rs` 已有双帧只读盘点，不自动领取 |
| 刮刮乐与福利 | `ScratchSession.cs`, `ScratchView.cs`, `TrialPanels.cs`, `WelfareIcon.cs`, `LotteryBar.cs` | P2 | `daily_tasks.rs` 已有明确刮奖和结果词基础路径 |
| 秘境降妖 | `TowerSession.cs`, `TowerLobby.cs`, `TowerExtra.cs`, `TowerSkills.cs`, `TowerSkillIcon.cs`, `MgTower27.cs`, `SkillGrid.cs`, `SkillScreen.cs`, `TrialPanels.cs` | P2 | `dungeon_tasks.rs` 已有进入、继续、下一关和结算基础路径，技能选择不清停手 |
| 队伍与副本 | `PartyAssembly.cs`, `TeamAdvice.cs`, `TeamCare.cs`, `TeamRelease.cs`, `TeamTactics.cs`, `DungeonAdvice.cs`, `DungeonCoach.cs`, `DungeonController.cs`, `DungeonCues.cs`, `DungeonHistory.cs`, `DungeonLessons.cs`, `DungeonPair.cs`, `CornerRoute.cs`, `CornerGeometry.cs`, `QuestSidebar.cs`, `TemporaryBag.cs` | P2 | `party_tasks.rs` 已有安全退队和单人回执，完整五开队伍编排仍待迁移 |
| 其他 Native 活动 | `NativeTask.cs`, `NativeRuns.cs`, `MgClient27.cs`, `MgBag27.cs`, `MgCatalog28.cs`, `MgGhost28.cs`, `MgPanel27.cs`, `MgPlan27.cs`, `MgRoute28.g.cs`, `MgSource27.g.cs`, `MgTower27.cs`, `JadeDirector.cs` | P2 | `native_tasks.rs` 已有低风险入口目录，外部 worker 和高风险活动仍隔离 |

### 视图、弹窗、背包、菜单和辅助模块

这些模块不能从任务清单中遗漏。它们属于跨任务依赖，建议在 P1/P2 随首个使用它们的活动迁移。

`AssistView.cs`, `BackgroundQuestion.cs`, `BagProof.cs`, `BagSortSession.cs`, `ButtonCrops.cs`, `CardBank.cs`, `CloudHints.cs`, `CornerGeometry.cs`, `CornerRoute.cs`, `DungeonCues.cs`, `FinalSweep.cs`, `Hint.cs`, `JadeMenu.cs`, `MapIcon.cs`, `ModelCenter22.cs`, `ModelDialog.cs`, `Overlay407.cs`, `Page.cs`, `PopupBook.cs`, `PopupPolicy.cs`, `PopupProof.cs`, `PopupSession.cs`, `PopupTransport.cs`, `PopupView.cs`, `QuestSidebar.cs`, `SkillGrid.cs`, `SkillScreen.cs`, `TaskMenu.cs`, `TargetBinding.cs`, `TemporaryBag.cs`, `TemporaryReturn.cs`, `TileButton.cs`, `TransitionHint.cs`, `WelfareIcon.cs`, `WindowBatch.cs`, `WindowHealth.cs`, `WindowProbe.cs`, `Word.cs`。

迁移这些模块时，先保留“识别不清即等待或停手”的语义。像素裁剪、颜色模板和动画判断只能作为辅助证据，不能重新成为点击门槛或绕过 OCR 安全门。

## 7. Rust 模块建议

下面是按职责拆分的建议，不要求一次实现完。

```text
src/native.rs       Win32 窗口、点击、快捷键、窗口健康
src/reader.rs       Reader 子进程协议、帧桥接、取消、重启
src/screen.rs       OCR JSON 和 Page 派生状态
src/engine.rs       Move、Task、SlotRunner、安全重试
src/activity.rs     活动列表、滚动、行级回执
src/master.rs       师门主路径和收尾回执
src/treasure.rs     宝图状态机和背包证明
src/quiz.rs         三界、科举、题库和模型候选
src/ghost.rs        捉鬼轮次、队长、续轮、回城
src/escort.rs       运镖次数、普通镖、押金和完成章
src/teams.rs        队伍释放、副本和五开票据
src/journal.rs      run.log、trace.log、JSONL 回执和脱敏
src/app.rs          五开调度、停止、配置和面板边界
```

## 8. 交付门槛

每个任务迁移都要满足以下顺序。

1. 先补离线 JSON/Reader 协议回放，覆盖正常、重复帧、遮挡、冲突、超时和错误分支。
2. 再运行 Rust 单元测试和静态检查。当前 `cargo test` 在本机被 MinGW 链接阶段阻断，错误是工具链找不到临时 `serde_derive` 产物，不能把这次失败解释成业务测试通过或失败。
3. 用未参与实现的验收者复核关键路径和反例，尤其是误点、重复接取、支付、队伍破坏和题目不清。
4. 最后才在隔离的真实游戏窗口做单号测试，再做五开。外部 Reader、游戏客户端版本和真实任务结果都需要独立实测，旧 C# 日志不能替代 Rust 运行证据。


### 未归入活动表的基础文件

以下七个优化版文件在跨域辅助层或报告层使用，单独列出以保证文件盘点完整。

| 文件 | 优先级 | Rust 处理 |
|---|---:|---|
| `Alarm.cs` | P2 | 运行提醒和超时提示，合并到 `journal.rs` 或 `app.rs` |
| `LocalRepair.cs` | P2 | Reader/本地资源修复提示，只读诊断，不自动替换用户文件 |
| `PartialReport28.cs` | P2 | 部分运行报告，迁移为 journal 到报告的只读投影 |
| `ProgressLens22.cs` | P2 | 进度视图和卡点筛选，合并到面板层 |
| `Sheet.cs` | P2 | WinForms 只读表格抽象，Rust 面板按平台重做 |
| `SoloResume.cs` | P2 | 单号续跑和断点恢复，依赖回执格式稳定后迁移 |
| `StallSession.cs` | P2 | 摆摊或购买卡点状态，涉及消费时默认人工确认 |
