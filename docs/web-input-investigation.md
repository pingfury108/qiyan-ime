# Web 表单中文输入激活问题：调查记录

调查日期：2026-12-24。用户描述：部分浏览器内的 Web 交互表单，激活后不能中文输入，即使栖言菜单已选中文。

## 已知事实，不等同于根因

- 当前系统安装 build 10；本次只读检查时栖言宿主 PID 34069 仍在运行。
- 最近一小时的隐私诊断中能看到 `mode=中文`，激活后能看到 `session_ready`；未见
  `session_failed` / `client_does_not_support_text_effects`。这些日志没有记录目标字段或客户端标识，
  不能证明出问题的那个字段收到了输入，更不能用它们否定用户观察。
- 当前栖言只使用 `handleEvent:client:`；激活时准备会话但不发送预编辑，关闭时只丢弃内部组字。
  build 9 起已移除关闭时向客户端发送 `ClearMarked`，因此不能直接套用其他输入法的关闭调用修复。
- 仍未获取具体浏览器名称/版本、字段类型、业务页面或最小复现步骤。未操作用户浏览器、修改配置、
  安装扩展、切换输入源、重启宿主或清理缓存。本轮没有声称已经修复此问题。

## 检索到的相近案例

### 1. 动态可编辑状态与原生焦点不同步

[Yab PR #1358](https://github.com/yetanotherbrowser/yab/pull/1358)（核对 GitHub API，open，2026-12-15）
报告了非常接近的症状：普通中文输入正常，但已聚焦元素由 `contenteditable=false` 变为 `true`，
或解除 `readonly` 后，只输出原始 Latin 字符。该浏览器的 CEF 外接文本输入桥要求有效 DOM
焦点 ID；可编辑状态更新时 DOM 焦点没有变化，原生输入上下文继续为 nil，直到焦点移到别的元素。

这是 **Yab 自定义 CEF 桥接的已复现问题**，不是已证实所有 Chrome/Brave 或所有 Chromium 都有
同样缺陷。报告中的修复在浏览器侧恢复可编辑目标和 NSTextInputContext，不能照搬到 IMK 输入法。

### 2. 普通地址栏正常，特定 Web 表单或插件不接收中文

[Squirrel issue #404](https://github.com/rime/squirrel/issues/404)（open，2020-03-20）报告 Chrome
沙拉查词插件、钉钉新建任务中中文不上屏；评论有 Catalina/Chrome 85、Big Sur 等复现。
这证明同类现象存在，但该记录没有给出可直接应用的通用修复。

[Squirrel issue #650](https://github.com/rime/squirrel/issues/650)（closed，2022）主要是 Chrome
收不到用户绑定的 Ctrl+Space，而 Shift 能切换。栖言用 bare Shift 与菜单切换，不将系统
Ctrl+Space 当作本产品切换键，因此这里只作分类参考，不认定同因。

### 3. IMK 焦点切换的跨进程同步调用互相等待

[MSIME PR #2460](https://github.com/metasequoiaime/msime/pull/2460)（merged，2026-10-01）用 Chrome
spin reports 和安装对照证明：客户端等输入法激活，输入法在关闭/激活阶段反向 `setMarkedText`
等客户端，两侧可能卡到 IMK XPC 超时。修复跳过无意义的空预编辑清除。

栖言已经避免关闭阶段文本调用，但应继续检查代理更换、重入和客户端能力失败的生命周期，不能
增加激活时强制上屏或强制清空来“唤醒”客户端。这种做法可能使焦点问题更严重。

### 4. 浏览器确实可能不提供输入上下文

核对 Chromium `159.0.8154.110` 的
[`RenderWidgetHostViewCocoa::inputContext`](https://github.com/chromium/chromium/blob/159.0.8154.110/content/app_shim_remote_cocoa/render_widget_host_view_cocoa.mm)：
`TEXT_INPUT_TYPE_NONE`、密码字段及部分曾经是密码字段的状态会返回 nil；安全字段应尊重其限制，
不能通过输入法侧强制绕过。它还会在原生菜单活动时将输入上下文委托给另一个文本客户端。
同文件 `becomeFirstResponder` 会取消旧组字，注释说明切换标签时 `resignFirstResponder` 未必调用。

[MDN inputmode](https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Global_attributes/inputmode)
说明它是输入设备提示，不是有效值校验规则。不能只因 `inputmode=numeric` 就断定禁用了中文；
应分别检查 `type=number`、只读/禁用状态和页面自己的过滤脚本。
[MDN compositionstart](https://developer.mozilla.org/en-US/docs/Web/API/Element/compositionstart_event)
说明浏览器组字事件的含义；页面处理 `beforeinput` / `input` / 受控组件更新时也可能自行丢掉文本。

另有 [Squirrel #435](https://github.com/rime/squirrel/issues/435) 记录 Chrome 对方向键和退格的
处理顺序。这是导航实机验收的风险提示，不是此次“不能中文”的证据。

## 已在用户指定页面进行的真实浏览器测试

2026-12-24 使用独立临时配置启动 Chrome `159.0.8154.113`，访问用户指定的本地
DeepSeek Harness（仅记录 origin `http://127.0.0.1:3080/`，不记录访问令牌）。系统 macOS
15.8.1，已安装栖言 build 10。没有安装 build 11、切换系统输入源或向服务发送消息。

实际发送原生 CGEvent 键盘事件；字段最终用原生鼠标点击聚焦，并记录 DOM 组字事件与 IME
模式日志。早期 CDP 仅在渲染层点击的步骤未必改变 Cocoa first responder，特别是从地址栏
返回网页时会造成假结果，因此不将那些步骤计入最终验证。

| 实际步骤 | 结果 |
| --- | --- |
| 英文状态，在网页会话输入框输入 nihao + 空格 | `nihao `，没有 compositionstart |
| 同一网页输入框按 Shift，再输入 | 仍为 `nihao `；可信 Shift keydown/keyup 到达网页，但没有模式切换 |
| 地址栏按 Shift 切回中文，原生点击原输入框后输入 | `你好`，compositionstart/end 各一次 |
| 中文状态，在网页输入框按 Shift 再输入 | 仍为 `你好`，没有切到英文 |
| 再完整重复英文 → 网页 Shift → 地址栏恢复中文 | 同样结果；最后恢复中文，输入框保留 `你好` 未发送 |

Chromium 同版本 `RenderWidgetHostViewCocoa::keyEvent:wasKeyEquivalent:` 在处理
`NSEventTypeFlagsChanged` 时进入非 keyDown 分支，直接 `ForwardKeyboardEvent` 到渲染器后
返回，而不是通过后面的文本输入上下文处理。地址栏采用另一套原生文本视图。实际对照支持：
**栖言依赖 flagsChanged 的裸 Shift 切换，在这个 Chrome 网页文本客户端中没有得到同样的
IMK 事件路由。** 这不是字典准备失败，也不是该 contenteditable 完全不能接收中文。

这次复现的是 Shift 切换失败；未证明用户提到的所有“菜单中文但实际英文”都同因。原生事件
由自动化生成，并非人工物理键盘操作；其他浏览器仍需分别测试。

证据：`designs/qiyan-web-input/native-test-results.json`；裁剪到输入框的截图
`designs/qiyan-web-input/native-app-composer.png`。截图和记录没有访问令牌或用户聊天内容。

## build 12 的兼容性优化

已实现 Shift+Space 备用键：从 keyDown 识别，走同一 `ToggleMode` 路径，不依赖网页是否
转交 flagsChanged。保留裸 Shift 和菜单，不切换系统输入源、不增加默认全局键盘钩子或
额外辅助功能权限。组合期切换按原文提交；Shift 释放不双触发，重复键只消耗，修饰键快捷键透传。

在同一个用户指定页面和独立 Chrome 中，用已安装 build 10 再次验证事件通路：原生输入
`nihao` 出现 `ni'hao` 预编辑，原生 Shift+Space 后上屏 `你好` 并产生 compositionend。
这是旧版已有“空格选候选”行为，支持备用键可以经 keyDown 到达 IMK；不是 build 12 的
新切换行为已实机通过。

build 12 新行为的回归覆盖无 flagsChanged 的三轮中英切换、组合期原文提交、过期点击、
重复键、Shift 释放、失焦复位和快捷键保护。实际安装后仍需重测英文 → 中文 → 英文 → 中文。
不得仅凭合成事件或旧版按键通路测试宣称所有浏览器表单已修复。

## 下一步如何区分

本地对照页：`designs/qiyan-web-input/probe.html`。使用真实浏览器和用户主动选择的输入法测试；
不要把 headless 或页面合成 CompositionEvent 自检当作真实 IMK 通过。

1. 普通 text、search、textarea、contenteditable 与问题字段对照。
2. 比较点击聚焦、Tab 聚焦、弹窗首次 autofocus、切换应用/标签返回。
3. 对同一个已聚焦元素测试解除 readonly / 恢复 contenteditable；移到另一个字段再返回是否恢复。
4. 对同一字段比较栖言中文模式与系统拼音，由用户主动切换。
5. 对照页面的 composition / beforeinput / input 日志与同一时间段宿主激活/事件日志。

| 观察 | 优先排查 |
| --- | --- |
| 普通控件正常，动态控件失败，重新聚焦恢复 | 浏览器/CEF 可编辑状态和原生焦点桥接 |
| 输入法有候选，但网页最终内容消失 | 页面校验、受控组件、组字事件处理 |
| 所有输入法都无法在某字段组字 | 字段类型、安全限制、浏览器或页面 |
| 系统拼音正常而栖言失败 | 栖言 IMK 客户端生命周期与回调，需针对性复现 |
| 宿主在问题时没有收到事件 | 输入上下文或按键路由；不是菜单选项能保证的 |
| 宿主报告客户端不支持文本效果 | 代理/字段切换与能力判断；保留原事件，不假装上屏 |

对照页不上传、不持久化输入，不记录字符、组字数据或输入值；只记录控件 ID、可编辑状态和事件
元信息。synthetic selftest 仅验证页面按钮、状态恢复和日志隐私，不能验证中文输入。

需要用户补充：浏览器名称及版本、具体页面/字段（不能分享链接时可提供字段类型和截图）、
点击/弹窗/Tab 哪种激活方式、失败时是直接出英文还是候选出现但不上屏、重新聚焦是否恢复。
