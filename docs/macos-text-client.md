# macOS 文本客户端协议与兼容性

核对日期：2026-12-21。修复版本：build 9。

## 崩溃证据

2026-12-21 22:56 的 Chrome 与两次 Brave 崩溃均经过 AppKit `setMarkedText`。
栖言宿主继续运行，浏览器主进程触发强制检查。Brave 崩溃地址的反汇编先比较
`0x7fffffffffffffff`，不相等则检查范围是否可表示为 32 位；报告里的 `rax` 为
`0xffffffffffffffff`，恰好落到 `ud2`。Chrome 报告也包含同一错误值。

原因是旧代码用 `usize::MAX` 充当 Cocoa `NSNotFound`。Foundation 将后者定义为
`NSIntegerMax`，它不是 `NSUIntegerMax`。不能以模拟客户端接受了一个整数代替协议正确。

## 统一边界

- 预编辑、清除预编辑、上屏都经 `text_client`，替换范围统一为 `{NSNotFound, 0}`。
  SDK 旧 IMK 注释有 location/length 都为 NSNotFound 的写法；现代 AppKit 和 Chromium 的
  原生桥接要求缺省替换的长度为 0，因此选用两侧兼容的零长度形式。
- 预编辑选区相对于传入字符串，用 `NSString.length` 的 UTF-16 单位；它不是 UTF-8 字节数、
  Rust `char` 数量或可见字符数。完整 Emoji 和组合序列仍作为一条字符串上屏。
- IMK 代理与 AppKit 文本控件的 selector 名不同：宿主调用 `selectionRange:`，由 IMK
  转发成客户端的 `selectedRange:`。不能直接混用它们。
- 整批效果发送前检查所需 selector。缺少能力时整批拒绝，不先修改一半文本。
- 候选定位先使用 IMK 文档规定的行内索引 0；不能拿 NSNotFound 当字符索引。
- `selectedRange` 不支持、包含 sentinel、字段越过 NSIntegerMax 或端点溢出时，不再调用
  `firstRectForCharacterRange:`。正常文档选区只取 location，发送零长度光标范围。
  不读取文档全文、不查询昂贵的 `length`，也不按应用名字设置不同的范围规则。
- `actualRange` 输出参数初始化为合法缺省范围，客户端未填写它时仍可使用合法矩形。
- SDK 允许 RTL 矩形为负尺寸：标准化为等价的正尺寸矩形。NaN、Inf、端点溢出与全零矩形
  不进入原生窗口定位；保持既有无光标时的回退，不扩大为应用特判。
- `deactivateServer:` / `inputControllerWillClose` 只取消内部组字、释放旧客户端并隐藏当前
  控制器拥有的面板，不再对正在关闭的代理发 `ClearMarked`。正常提交仍由客户端存活期间的
  `commitComposition:` 与输入处理执行；其他控制器的面板不受影响。

## 验证与边界

`text_client_contract.rs` 使用严格的 Cocoa 整数范围模型与 Chromium 32 位转换模型，模拟
真实 IMK 代理回调。测试先运行旧代码：8 项中 7 项失败；修复后全部通过。覆盖首次组字、
独立上屏、取消、UTF-16、无效文档范围、可选输出未填写、RTL 与无效矩形。

`--check-text-client` 在独立进程主线程创建隐藏的真实 `NSTextView`，验证在「前后」之间
预编辑并上屏中文、Emoji 和家庭 ZWJ 序列，以及替换已选文本。断言前后文本不损坏、
光标按 UTF-16 放置、marked text 清除。不启动 IMKServer、不发系统按键、不选择输入源。
已有真实 MSIME + 合成 NSEvent + 模拟客户端测试继续覆盖数字选词、取消、失焦与中英切换。

这些测试验证本次协议修复，不表示所有第三方自定义客户端已经实机验收。Chrome、Brave、
Chromium 地址栏和其他应用的真实 IMK/IPC、重入、失焦行为仍需安装后确认。

## 核对资料

1. Apple [NSNotFound](https://developer.apple.com/documentation/foundation/nsnotfound)，SDK
   `Foundation/NSObjCRuntime.h`、`NSRange.h`：sentinel 与无符号范围字段的区别。
2. Apple [NSTextInputClient](https://developer.apple.com/documentation/appkit/nstextinputclient)，SDK
   HIToolbox `IMKInputSession.h`：预编辑相对选区、文档相对替换范围、不可用范围、索引 0、
   可选实际范围与负尺寸矩形。
3. Chromium `159.0.8154.110`
   [range_mac.mm](https://github.com/chromium/chromium/blob/159.0.8154.110/ui/gfx/range/range_mac.mm)、
   [range.h](https://github.com/chromium/chromium/blob/159.0.8154.110/ui/gfx/range/range.h)、
   [bridged_content_view.mm](https://github.com/chromium/chromium/blob/159.0.8154.110/components/remote_cocoa/app_shim/bridged_content_view.mm)：
   NSNotFound 识别、32 位 checked cast、文本客户端转发。
4. Squirrel 提交 `5304e300cf5c57eb25b0541440aaf3c9921168b6`
   [SquirrelInputController.swift](https://github.com/rime/squirrel/blob/5304e300cf5c57eb25b0541440aaf3c9921168b6/sources/SquirrelInputController.swift)：
   UTF-16 选区、候选定位索引 0 与正常提交时机。不同产品的失焦提交策略不直接照搬。
5. McBopomofo 提交 `154a5537b6e22cafc057d2f3b00674662d261b5c`
   [InputMethodController.swift](https://github.com/openvanilla/McBopomofo/blob/154a5537b6e22cafc057d2f3b00674662d261b5c/Source/InputMethodController.swift)，
   [issue #346](https://github.com/openvanilla/McBopomofo/issues/346)：部分客户端在关闭阶段处理
   IMK 远程文本调用会超时，关闭时应避免无必要的外部文本调用。
