# 架构与约束

## 进程与模块

```text
正在输入的应用
    ↕ InputMethodKit（objc2 绑定）
qiyan-macos: IMKInputController 子类
    ├─ 按键 → qiyan_core::Key
    ├─ 会话（单一组字状态）
    ├─ 文本客户端（marked text / insertText / 光标位置）
    └─ NSPanel（非激活）+ NSH AppView（qiyan_ui::Candidates）
            ↕ 事件桥（snapshot 通道 / 点击回调）
qiyan-core → qiyan-msime → msime-engine
```

全部产品源码为 Rust，没有 Objective-C / Swift 源文件；Apple 框架经 `objc2` 调用。

## 不变量

1. **引擎拥有组字状态。** `qiyan-core` 只解释动作、维护分页与高亮，界面不保存第二套状态机。
2. **效果有序。** 一次动作产出 `SetMarked` / `ClearMarked` / `Insert` 列表，宿主按序应用；
   提交前必定先清除 marked text。
3. **候选点击必须带版本。** `CandidateStamp { session, revision, page }` 三者任一不符即拒绝，
   防止快速输入后点到旧行、或跨会话提交。
4. **分页在核心层。** 引擎返回完整候选列表，核心层按 `page_size` 切页，数字键、空格、鼠标点击
   统一映射到全局行号。
5. **线程边界固定。** IMK 回调、会话、引擎在主线程串行；NSH 在自己的引擎线程渲染；点击经
   `DispatchQueue.main` 回到主线程再执行选词。

## 候选面板

- 用 `NSPanel`，`Borderless | NonactivatingPanel`，`PopUpMenu` 层级，透明背景，无焦点能力。
- NSH 的嵌入视图**必须在可见窗口里才会挂载**：面板按光标位置创建 → `orderFrontRegardless` →
  `load(root)`，随后再发送首条快照。
- 尺寸按候选文字估算（CJK 按整字宽、ASCII 按 0.62 倍字号），横排单行，高度固定。
- 光标位置来自客户端的 `firstRectForCharacterRange:actualRange:`；取不到时退回鼠标位置。
- 下方空间不足时翻到光标上方，并夹在屏幕可视区域内。

## 事件桥

`nsh_platform_macos` 的 host 通道需要 `capabilities.host` 授权，嵌入的 Rust 根组件默认拿不到，
因此候选界面用自有桥：

- 快照：`tokio::sync::mpsc` 无界通道，宿主 `send_view`，组件内 `spawn` 等待并写 signal；
  最近一条快照会被保留，供晚挂载的表面重放。
- 点击：`on_click` 注册的处理函数在组件按压时调用，宿主在其中把工作派发回主线程。
- 不轮询，不依赖宿主能力授权。

## 存储

- 词库：只读，随 bundle 发布在 `Contents/Resources/EngineResources`。
- 学习数据：`~/Library/Application Support/app.qiyan.ime`，由引擎管理。
- 引擎的跨进程词库租约（`DictionaryAccess`）由 `MsimeRuntime` 持有，进程内共享。

## 已知缺口

- 输入源注册受系统限制（见 README「已知限制」）。
- 维护（词库更新、重置学习）需要独占租约与「等待空闲」协调，尚未实现。
- `page_size` 变更会取消当前组字（避免旧布局行号错位），配置 UI 尚未接入。
- 候选宽度为估算值；后续可改用 CoreText 测量。
