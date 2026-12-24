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

- 用 `NSPanel` 子类，`Borderless | NonactivatingPanel`，`PopUpMenu` 层级，明确禁止成为 key/main window。
- 宿主启动时准备一份隐藏的进程级共享面板，和 `qiyan_ui` 的单通道一致；不能为每个控制器创建
  不同表面，否则最后挂载的表面会夺走较早表面的更新。首次组字先发快照再显示窗口，避免空白闪现。
- NSH 根元素和原生内容容器共用 10pt 圆角，候选项保留 6pt；嵌入视图显式透明，容器裁剪子层。
  原生离屏像素测试与实际预览截图都验证四角透明，不是圆边框外仍铺着方形白底。
- 尺寸按候选文字估算（CJK 按整字宽、ASCII 按 0.62 倍字号），横排单行，高度固定。
- 优先通过 IMK `attributesForCharacterIndex:lineHeightRectangle:` 的 inline 索引 0 取光标；
  必要时使用 `selectedRange` 的合法位置调用 `firstRectForCharacterRange:actualRange:`，
  不发送客户端未支持的可选方法，不用 NSNotFound 作为字符位置。
- 下方空间不足时翻到光标上方，并夹在屏幕可视区域内。

## IMK 输入与语言状态

- 控制器直接接收 `handleEvent:client:`，不混用 keybinding/text 回调，不设置空的事件代理类。
- 事件掩码包含按键、修饰键变更、鼠标按下和滚轮。裸 Shift 只有无其他键/鼠标参与的按下释放
  才产生 `ToggleMode`；Shift+Space 是显式 keyDown 快捷键，不依赖 flagsChanged。其重复事件
  产生 `Consume`，不改变模式或漏出空格；该次 Shift 释放也不再切换。鼠标事件先确认当前
  候选再透传，滚轮只取消 Shift 单键判断。
- `Session::InputMode` 拥有中英状态：中文交给引擎，英文透传，切换时提交待完成拼写原文。
  宿主进程记忆用户语言选择，新客户端不复用旧组字；旧控制器不能清掉另一控制器的焦点。
- 激活与首次按键都可准备会话。客户端文本效果先整批检查所需方法，Objective-C 回调时不持有
  RefCell 借用；无候选时只隐藏面板，不再无条件查询客户端光标。
- Native 菜单显示中文/英文勾选及 Shift / Shift+Space 提示，保持现有品牌图标与系统源 ID
  不变；没有额外托盘 UI。备用键仍使用既有模式变更路径，不增加全局事件监听或权限依赖。
- 生命周期诊断通过 NSLog 进入统一日志，仅记录阶段、模式、计数和初始化错误，不记录输入内容。
  原生管线测试不启动 IMK 连接或真实候选窗口，也不向应用发送合成按键。

## 标点策略与设置

- `PunctuationMode` 独立于中英模式。中文模式可选中文或英文标点，英文模式仍透传原始事件。
- macOS 将实际标点字符映射为 `Key::Punctuation`，数字键和 Shift 组合符号不混用。
  `-` / `[` 与 `=` / `+` / `]` 在有候选时翻页，空闲时才走标点；本地模式的输入符号优先。
- 核心层传递当前页高亮候选的全局索引；MSIME 适配层先处理引擎声明的拼写符号、拼音撇号
  与微软双拼分号，再用 `finish(index)` 完成整段并追加标点。不能只 `select(index)` 后
  丢弃剩余拼写，也不能固定上屏首屏首选。无映射或英文标点在空闲时交还应用处理。
- 标点映射、引号交替由 MSIME 维护；不增加自动括号补齐、光标移动或应用特判。
- 宿主持有进程级 `Settings`，原生菜单单选。标点偏好变更不改变候选版本、组字或候选页；
  新会话继承设置，已有控制器在下一次输入前同步。中英切换和失焦不重置偏好。
- 设置在个人数据根目录 `settings.json` 原子保存，成功后才改变内存状态；启动读取损坏文件
  时记录简短错误并使用默认值，读取不写文件。不修改系统输入源偏好或学习数据。

## 候选导航

- ASCII 翻页键保留 `Key::Punctuation` 的原字符，核心层按候选状态决定翻页或正常符号输入；
  Page Up/Down 是纯导航动作，不再与方括号含义混用。`Engine::takes_symbol` 让本地模式与
  引擎声明的拼写符号优先处理，避免网址、表达式里的加减号被抢走。
- `CandidatePrev` / `CandidateNext` 移动全局候选索引，再还原页号与页内高亮；候选首尾停住。
  翻页重置页内高亮，修改拼写后回到首屏。导航不调用引擎编辑、不发送文本效果。
- 单页与翻页边界返回已处理且带当前快照，不能漏出按键或误隐藏面板；空闲与英文模式透传。
  数字选词仍按页内位置，空格与框架提交按高亮位置，鼠标仍校验 session/revision/page。
- NSH 页码使用现有 11pt 次要文字色，不增加可聚焦控件；原生宽度包含页码 shaped metrics。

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

## Emoji 候选混排

- MSIME `expressive.emoji_candidates` 默认打开，配置 API 可关闭；其余混排成员保持原值。
  只复用引擎普通候选排序、分页、版本戳与提交，不增加按键入口或第二份候选面板。
- `xtask` 校验固定上游数据的大小/SHA-256后，在新数据库中只建 `emoji`、`emoji_pinyin` 和
  来源 `metadata`；原始整库只用于临时提取，不随包分发。过滤失败不替换已有输出。
- 包验证拒绝完整符号/颜文字库、损坏数据与缺失/变动的 Emoji 许可通知。
- 中文首选保持在 Emoji 前；上屏字符串完整通过 `NSString`，UTF-16 范围与组合序列有原生测试。
- AppKit 按系统字体测量候选宽度；不按码点个数估算 Emoji。固定样例原生截图已验证彩色显示。

## 原生文本协议

build 9 的原生边界统一使用 Foundation `NSNotFound`，拒绝无效文档范围、标准化 RTL
光标矩形，并在 IMK 关闭阶段只丢弃内部状态、不再向旧代理发文本。正常输入和框架请求的
提交仍经同一文本效果链路。详见 [`macos-text-client.md`](macos-text-client.md)。

## 已知缺口

- build 5 的系统安装、登记与图标已通过用户实机验收；build 6 输入管线与中英状态已实现，
  合成原生事件/模拟客户端测试通过，但真实 IMK 自动启动、应用打字和菜单操作仍待实机验收。
- 维护（词库更新、重置学习）需要独占租约与「等待空闲」协调，尚未实现。
- `page_size` 变更会取消当前组字（避免旧布局行号错位），配置 UI 尚未接入。
- Emoji 数据使用固定版本；新增表情与系统字体兼容性需要后续更新验证。
- build 7 的共享候选面板、组合期占位显示与真正透明圆角已通过回归和原生预览验证；
  真实客户端组合输入时的持续显示仍待更新后实机验收。
