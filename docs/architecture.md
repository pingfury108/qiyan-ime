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

## 安装与注册

- 产品标识来自 `qiyan_core::product`：`app.qiyan.inputmethod.Qiyan`，简体中文模式为其
  `.Hans` 后缀。连接名从 Bundle ID 派生为 `<Bundle ID>_Connection`。
  Info.plist 模板由同一元数据展开，宿主不另写一套 ID 或连接名。
- 名称与标识分离：`InfoPlist.strings` 为父源及 `.Hans` 模式分别映射显示名，
  包含简体中文和英文两套资源；应用的 `CFBundleDisplayName` 不能替代模式名。
  栖鸟 Q 的 SVG 只作为设计源，系统输入源引用同一几何导出的 16 pt
  `QiyanInputSourceTemplate.pdf`。不能同时打包同名 SVG/PDF，否则 AppKit 会合并为逻辑尺寸不同的表示。
  `qiyan_macos::icons` 在主线程只读检查完整文件名和不带扩展名的真实 AppKit 加载尺寸、表示数、
  模板属性，并测量单项菜单总高度；不缩放错误资源来掩盖问题、不激活应用或登记输入源。
  打包在签名前验证图标、语言资源和模式名，不因品牌更新改变源 ID 或连接名。
- 输入法只安装到 `/Library/Input Methods/Qiyan.app`。个人数据仍保留旧的数据目录名，
  不因修正输入源 ID 而重置已有学习。开发预览不安装到系统。
- `qiyan_macos::registration` 封装 TIS，并与安装器共享查询及验收逻辑。发现输入源与用户
  启用输入源是不同状态；父源及可选模式均发现才算已登记。显式安装/登记仅补开关闭的父源，
  通过公开 TIS API 操作并重新查询，不启用用户关闭的模式，也不选择当前输入法。
  父源仍关闭或独立探针后续查不到时不能报告安装可用。
- `xtask` 将打包校验、安装和 LaunchServices 处理分开。只清理本产品精确匹配的当前/旧 ID
  登记，不删除其他应用。文件替换失败回滚；登记失败保留新包及原包备份并退出非零。
- 不直接写 `com.apple.inputsources` 或 HIToolbox 偏好，不改变用户选择的输入源。
- 登记后用 3 个独立进程以 2 秒间隔复查父源和模式，不让注册进程自身的缓存掩盖状态丢失。
- 注册验收后才处理设置页缓存；先只读报告设置扩展实际打开的缓存路径，仅清理存在的两份
  用户目录缓存，零文件不报刷新成功。设置或扩展仍在运行时跳过，不修改系统缓存。

## 已知缺口

- build 5 的系统安装、登记与图标已通过用户实机验收；实际打字仍直接输出英文，
  IMK 宿主启动、会话激活与按键处理链路待排查，中英文状态切换尚未实现。
- 维护（词库更新、重置学习）需要独占租约与「等待空闲」协调，尚未实现。
- `page_size` 变更会取消当前组字（避免旧布局行号错位），配置 UI 尚未接入。
- 候选宽度为估算值；后续可改用 CoreText 测量。
