# Agent Memory

这是 `bbrs-agent` 对不可变记忆帧的运行时封装。它负责把会话、工具执行和完成动作转换为帧，并把预算内的工作视图交给引擎。底层帧模型和存储位于 `crates/bbrs-memory/src/frame/`。

## 模块

| 文件 | 职责 |
|---|---|
| `facade.rs` | 管理 FrameStore、当前 session/turn 和模块协调 |
| `recorder.rs` | 将 Write/Edit 转为 Artifact，将检查命令转为 Evidence |
| `inspection.rs` | 检测相同内容的重复成功读取 |
| `completion.rs` | 完成策略、证据和版本校验、Outcome |
| `carryover.rs` | 明确续作时继承上轮 partial/blocked 义务 |
| `fold.rs` | 上下文摘要对应的 Summary 帧 |
| `context.rs` | 预算化工作视图和临时提醒 |
| `tool.rs` | `CompleteTask` 控制接口 |

## 数据流

```text
run 开始
  ├─ 追加 Goal
  └─ 明确“继续”时继承最近的 partial/blocked Outcome

工具轮次
  ├─ Write/Edit → Artifact
  └─ tsc/test/e2e → 绑定当前 Artifact 的 Evidence

模型请求前
  └─ FrameStore → WorkingView → 预算渲染

完成
  ├─ CompleteTask 在工具执行前校验
  ├─ 只接受当前有效的 Evidence
  └─ 接受后追加 Outcome
```

## 完成门禁

`complete` 必须引用当前仍适用的 Evidence。文件再修改后，旧 Evidence 不再适用于新版本。

任务不会根据用户请求中的 UI、页面或写入等关键词自动生成检查要求。要求只能来自显式 Constraint、继承 Outcome 或其他进入上下文的帧。没有显式要求时，修改过 Artifact 的 `complete` 仍必须引用至少一条当前有效的通过证据。

完成动作幂等：已接受的状态不会重复追加 Outcome；partial 只有带新证据升级为 complete 时才追加新结果。

## 会话与上下文

- 帧追加到 `<session-dir>/frames.jsonl`。
- 每帧包含序号、前一帧校验和及 SHA-256。
- 不完整尾记录可在恢复时丢弃，中间损坏直接报错。
- 自动摘要成功后追加 Session 范围 Summary 帧，记录父帧链。
- 工作视图只投影当前 run，默认预算 2000 token。

## 已移除

Content Card、Knowledge Card、对象内容库、`RecallContent`、长期 `Memory` 工具以及 Card/关键词检索不在此模块中。

## 测试

测试统一位于 crate 的 `tests/` 目录，不放在生产模块旁边。
