# 梦幻西游时空区五开助手 · Rust AI 版

这一目录是新 Rust 工程，不覆盖旧 C# 版本和已经交付的 v4 包。

## 运行模型

每个游戏窗口有独立槽位和独立 Reader 通道。单槽位循环为

1. 读取当前窗口的 OCR 结构化画面
2. 把画面、任务目标和上一动作交给 AI 适配器
3. 只接受 `tap`、`shortcut`、`wait`、`finish`、`fail` 五种动作
4. Rust 安全层检查坐标、等待时间和动作格式
5. 通过 Win32 `PostMessage` 后台输入
6. 重新识别画面，确认文字状态变化或有限重试

AI 没有直接调用系统输入的权限。AI 返回越界坐标、过长等待、空动作或无法解析时，当前槽位会结束为“未核实”。

## AI 适配器

Rust 通过 `CommandPlanner` 调用外部适配器。适配器从标准输入读取一个 JSON 对象，向标准输出返回一个 `AiDecision` JSON 对象。这样可以接本地模型、OpenAI 兼容网关或用户自己的 Python/Rust Agent，同时不把 API key 写进主程序。

建议先使用本地模型或内网网关。适配器必须有超时，必须输出单个动作，不允许返回脚本、命令行或任意系统路径。

## 当前阶段

- 当前默认先跑一路。Rust 核心已经包含 OCR 画面解析、文字指纹、有限重试、AI 动作安全校验和可扩展的五路独立调度。
- Windows 后台输入层已经接入 Rust 原生 FFI，支持窗口发现、客户区映射、后台点击和组合快捷键。
- Reader 协议和 `SlotIo` 已接入。师门任务先走内置安全流程，支持领取、去完成、自动选项、奖励确认和结束。购买、摆摊、交易、充值和看不清的分支会停止等待人工核实。
- 宝图任务已加入一路规则流程，活动行按同一行按钮配对，只使用普通藏宝图。三界奇缘和科举乡试进入 AI 适配器，离线题库状态机已提供给后续接入固定题库。
- 捉鬼和普通运镖已加入单窗口规则状态机。捉鬼按轮次和续轮提示处理，运镖只允许普通镖并在押金、支付或高级镖画面停手。
- 活跃只读盘点、帮派签到、趣闻鉴赏、百草谷和刮刮乐已加入安全规则状态机。趣闻中的点赞、关注和公开动作会停手。
- JSONL 运行日志会记录槽位、动作和结果，并过滤密钥、密码、验证码、账号标签和 URL。
- 秘境降妖、普通副本、队伍安全释放和 Native 活动目录已接入。战斗、加载、技能选择不清、队伍破坏和付费画面会等待或停手。
- 五路 OCR 识屏有三路全局并发门控，超过五秒会返回识屏拥塞错误。
- 控制台运行时按 Ctrl+C 会走任务停止回调，单窗口和五路都会先停任务再退出。
- 五路调度保留在核心中，等一路真实验收后再逐步放大到五路。
- 旧版任务结果不直接当成 Rust 版本已经实机可用，必须逐个任务重新验收。

## 本地检查

```powershell
cargo test
cargo run -- --self-test
```

## Windows 运行入口

发布目录里的 `Wuji30-RustAI.exe --list-windows` 只枚举窗口，不发送输入。

配置 `WUJI30_AI_ENDPOINT`、`WUJI30_AI_MODEL` 和可选的 `WUJI30_AI_API_KEY` 后，可以使用下面的入口启动一路 AI。启动前只需要确认一个游戏窗口和 Reader 目录存在。

```powershell
Wuji30-RustAI.exe --run-ai "宝图任务" --reader .\Reader\_internal --ai-command .\ai_adapter_example.py
```

师门先使用内置安全流程，命令如下。

```powershell
Wuji30-RustAI.exe --run-ai "师门任务" --reader .\Reader\_internal
```

宝图任务也有内置安全流程。

```powershell
Wuji30-RustAI.exe --run-ai "宝图任务" --reader .\Reader\_internal
```

其他已接入的单窗口规则任务如下。

```powershell
Wuji30-RustAI.exe --run-ai "捉鬼任务" --reader .\Reader\_internal
Wuji30-RustAI.exe --run-ai "运镖" --reader .\Reader\_internal
Wuji30-RustAI.exe --run-ai "帮派签到" --reader .\Reader\_internal
Wuji30-RustAI.exe --run-ai "活跃领奖" --reader .\Reader\_internal
Wuji30-RustAI.exe --run-ai "百草谷" --reader .\Reader\_internal
Wuji30-RustAI.exe --run-ai "刮刮乐" --reader .\Reader\_internal
```

三界奇缘和科举乡试默认走 AI 适配器。没有配置 AI 网关时会安全返回 `fail`，不会点击题目。

如需强制让师门也走外部 AI，添加 `--ai-only`。没有配置 AI 网关时，适配器会返回 `fail`，不会向游戏发送输入。

一路验收后，五路入口仍可手动启用。

```powershell
Wuji30-RustAI.exe --run-five-ai "宝图任务" --reader .\Reader\_internal --ai-command .\ai_adapter_example.py
```


## 公开仓库说明

仓库只保存 Rust 源码、测试、文档和 CI 配置。Reader 运行时、Windows 发布程序、日志和压缩包不进入 Git。可运行包由本地验收后单独发布。

## Codex 参与标注

本项目允许 Codex 参与代码实现、重构、测试、审查和发布。相关 Pull Request 使用 `codex-assisted` 标签，并在描述中写明参与范围。最终合并仍由维护者审核。详细规则见 [CODEX.md](CODEX.md)。

