# 栖言输入法（Qiyan）

macOS 上从零实现的独立输入法：InputMethodKit 宿主、MSIME 引擎与 NSH 候选界面全部由 Rust
编写，不包含 Objective-C / Swift 源码。

当前进度：build 5 的安装、登记与图标已通过用户实机验收；build 6 经独立用户登记和手动后台
启动后，用户确认可以切换并正确上屏，但组合期候选显示仍有问题。build 7 修正共享候选面板、
组合期显示与真正透明圆角，原生预览和回归测试通过。**build 7 的真实组合输入与中英切换仍待验收**；
自动登记保持与按需启动尚未完全解决，不能以 `Ready` 或模拟客户端测试代替实际输入功能正常。

## 目录

```text
crates/qiyan-core/    输入动作、分页、快照与版本校验（无平台依赖）
crates/qiyan-msime/   MSIME 适配层
crates/qiyan-ui/      NSH 候选组件与事件桥
platforms/macos/      InputMethodKit 宿主、候选面板、文本客户端
xtask/                词库下载、打包、安装、注册检查
```

## 环境

- macOS 14 及以上（NSH macOS 后端的最低版本）
- Rust stable（`rust-toolchain.toml`）
- Xcode Command Line Tools

## 准备词库

引擎不自带词库：

```sh
cargo run -p xtask -- fetch-dict
```

词库落到 `data/msime-dictionary/`（约 96 MB，已被 `.gitignore` 忽略）。词库的许可证与引擎
代码不同：主体为 GPL-3.0，n-gram 表为 CC-BY-SA-4.0，逐项见上游 `msime-dictionary` 发布。

## 构建、安装与启用

```sh
cargo run -p xtask -- bundle          # 构建并原生校验 dist/Qiyan.app，不安装
cargo run -p xtask -- check-icons     # 只读：AppKit 实际加载尺寸、表示数、模板属性和菜单高度
cargo run -p xtask -- install-system  # 安装到 /Library/Input Methods，需要管理员授权
cargo run -p xtask -- register        # 系统级登记 + 当前用户启用/复查，不重新构建
cargo run -p xtask -- doctor          # 只读：安装、签名、LaunchServices、TIS
cargo run -p xtask -- sources         # 只读：当前父源和简体中文模式
cargo run -p xtask -- uninstall       # 删除系统安装，保留个人数据
```

`install` 是 `install-system` 的别名，不再生成用户目录副本。如有之前的用户目录安装，
可用 `cargo run -p xtask -- uninstall-user` 移除；安装器遇到两份实体副本会先拒绝更新。

安装完成后到 **系统设置 › 键盘 › 文字输入 › 输入源 › 简体中文** 添加「栖言输入法」。
默认使用 ad-hoc 签名，不查找本机证书，也不需要钥匙串授权；系统目录安装所需的 sudo 授权
与代码签名是两件事。正式分发时再显式设置 `QIYAN_SIGNING_IDENTITY` 并完成公证。

### 注册流程与状态

- Bundle ID 为 `app.qiyan.inputmethod.Qiyan`，必须包含完整的 `.inputmethod.` 段；
  可选模式为 `app.qiyan.inputmethod.Qiyan.Hans`，语言声明为 `zh-Hans`。
- 连接名由 Bundle ID 自动生成：`app.qiyan.inputmethod.Qiyan_Connection`，不能使用任意
  `..._Connection` 名称。同一份 Rust 元数据生成 Info.plist 并供 IMK 宿主、安装器、诊断使用；
  打包时校验 ID、连接名、类名、模式、语言、图标及实际资源，阻止元数据漂移。
- 安装先暂存、校验和签名验证，再停止安装位置的旧进程、保留备份并重命名替换；
  替换失败尝试回滚。注册失败保留新安装和旧备份，退出非零，不伪装成功。
- 清理本产品当前及旧 ID 在 LaunchServices 中的竞争登记（包括 dist 构建产物），
  刷新已安装路径；先以 root 调用公开 TIS API 做系统级登记，再由登录用户运行输入法的登记与
  启用命令。两者不同：普通用户登记更新用户缓存，沙盒应用可能读取系统级缓存。
- 注册、启用与选中是三个阶段。显式安装/登记时，查询父源和 **selectable** 的简体中文模式；
  父源关闭时用 `TISEnableInputSource` 仅补开父源，随后复查真实状态。不启用用户关闭的模式，
  不选择或切换当前输入法，不直接重写系统白名单或用户偏好。
- 最多重试三次；安装器再启动 3 个独立只读探针，间隔 2 秒，确认登记与父源启用状态没有立即
  丢失。启用返回 0 但父源仍关闭、或后续探针查不到，都退出失败。这不是长期稳定性的验收替代。

| 输出 | 含义 |
| --- | --- |
| `Missing` | 未发现输入源，命令失败 |
| `Incomplete` | 父源或可选模式缺失，命令失败 |
| `ParentDisabled` | 已登记但父源关闭，安装/登记验收失败 |
| `RegisteredDisabled` | 父源已启用，模式仍关闭，保留用户选择，可在设置里添加 |
| `Ready` | 父源和可选模式均已启用 |

设置添加页若仍显示旧内容，先完全退出系统设置，再运行：

```sh
cargo run -p xtask -- refresh-settings
```

命令先用 `lsof` 只读报告设置扩展实际映射的缓存路径。设置或扩展仍在运行时拒绝清理；
关闭后仅清理确实存在的两份用户目录缓存，不删除系统缓存或整个扩展目录，不重启 cfprefsd。
零文件被清理时明确报告没有刷新，不能将该提示当作添加页面已更新的证据。

本机曾观察到 KeyboardSettings 映射 `/System/Library/Caches/com.apple.IntlDataCache.le.kbdx`，
而不是安装器原先假定的用户缓存。`doctor` 现在也会报告实际映射；不会直接改写系统缓存。

### 已安装但设置页查不到：补系统级登记

本机曾出现：用户缓存包含栖言，但 KeyboardSettings 映射的
`/System/Library/Caches/com.apple.IntlDataCache.le.kbdx` 不包含它。
仅以登录用户登记不足以更新这份系统级缓存。修复依据见
[XSIME 的系统级登记说明](https://github.com/scholay-xsime/xsime/blob/790d6f094a27465d4507c731b4b9b206aa94fc42/docs/macos/input-source-cache-recovery.md)，
鼠须管的 postinstall 也将 root 登记与用户启用分开。

已经安装正确 bundle 时无需重新复制或打包：

```sh
cargo build --locked -p xtask
sudo ./target/debug/xtask register-system-cache
```

该开发命令只允许 root 对固定的系统安装路径做 TIS 登记，先校验 bundle 与签名；
不直接写缓存、不删除缓存、不启用 root 的输入源，也不修改登录用户的输入源选择。
之后在系统设置的简体中文列表里添加。系统级发现成功不等于用户启用成功，必须分别验收。
以后 `install-system` 和 `register` 会自动补上这一步。

### 对早期排查结论的更正

Apple 的 TextInputSources.h 明确支持系统目录和用户目录，并将登记后的即时查询作为
TISRegisterInputSource 的用途。栖言固定使用系统目录是产品安装策略，不代表用户目录不受支持。
此前“必须注销”“只有 Developer ID 才能注册”“root 写白名单才能出现”等说法没有得到验证，
已撤回。旧实现使用的末尾 `.inputmethod` 不符合社区验证的命名约定；同时缺少竞争登记处理，
还把查不到输入源当作成功。新流程必须用实际注册结果验收，不能以进程启动或 API 返回 0 替代。

参考：[Apple IMKServer](https://developer.apple.com/documentation/inputmethodkit/imkserver/init(name:bundleidentifier:))、
[命名约定及末尾 inputmethod 的问题](https://stackoverflow.com/questions/8960016/input-method-imkit-setup-trouble#9220542)、
[OpenRadar 21376022](https://openradar.appspot.com/21376022)、
[鼠须管安装脚本](https://github.com/rime/squirrel/blob/master/scripts/postinstall)、
[MSIME 连接名修复](https://github.com/metasequoiaime/msime/pull/2989)、
[关闭父输入源的补开修复](https://github.com/metasequoiaime/msime/pull/11656)。

旧排查曾添加的本项目白名单条目以及本地测试证书，不由本次安装器自动重写或删除，
避免影响其他输入法和钥匙串。新版本不再依赖它们。

## 标志与显示名

标志采用「栖鸟 Q」：Q 环内的小鸟剪影，品牌色为青绿 `#24665A`。
设计预览和可编辑源文件在 `designs/qiyan-brand/`：

- `preview.html`：浅色、反白、实际尺寸及输入源列表的设计预览（不是安装截图）。
- `qiyan.svg`：品牌版；`qiyan-template.svg`：同一几何的单色版。
- `qiyan.pdf`：16 × 16 pt 的透明底模板矢量图，是系统图标的设计目录副本。

重新生成图标时需要 `librsvg` 提供的 `rsvg-convert`，运行：

```sh
cargo run --locked -p xtask -- icons
```

它只生成设计资源和 `platforms/macos/resources/QiyanInputSourceTemplate.pdf`，不安装或登记。
普通打包直接使用已生成的 PDF，不需要图标转换工具。SVG 只留在设计目录，绝不复制进 bundle：
AppKit 会将同名 SVG/PDF 合并为多种图像表示，64pt SVG 会使 16pt 输入源图标撑大菜单和列表。
父源和模式只引用专用的 `QiyanInputSourceTemplate.pdf`，`Template` 后缀让 AppKit 自动识别模板图像。
打包在签名前进行原生 AppKit 校验；按完整文件名和不带扩展名加载都必须是 16pt、单一表示，
不带扩展名加载还必须是模板图像。校验只测量菜单、不弹出窗口、不登记输入源、不切换输入法。

可单独检查已生成的包：

```sh
cargo run --locked -p xtask -- check-icons dist/Qiyan.app
```

回归测试在临时 bundle 中重建同名 SVG 冲突，并在独立子进程的主线程调用 AppKit，
确认 64pt 合并表示和异常菜单高度会被发现；不修改系统安装或输入源缓存。
这些测试不能替代三个系统入口（添加列表、已添加列表、输入菜单）的安装后实机验收。
打包同时生成 `zh-Hans.lproj` 与 `en.lproj/InfoPlist.strings`，用精确的父源和 `.Hans` 模式 ID
映射显示名：中文「栖言输入法」、英文「Qiyan」。缺少任一模式名称或语言资源会使校验失败。
更新后需安装新 bundle 才会改变系统里的图标和名称；源 ID 与连接名不变。

## 候选栏外观与持续显示

build 7 的候选栏外框为 10pt、候选项为 6pt。NSH 根元素与原生内容容器共用半径，
嵌入视图显式透明并裁剪子层；原生离屏测试验证四角 alpha 为 0、中心为 1。
实际 Rust/NSH 预览截图在 `designs/qiyan-candidates/native-rounded.png`，自包含查看页为
`designs/qiyan-candidates/preview.html`；不是用 CSS 圆角包装一个方形截图。

候选界面只维护一份进程级共享面板，与 UI 单通道一致，避免多个控制器各建表面后更新被最后
挂载的表面夺走。窗口明确禁止成为 key/main window；旧控制器结束时不能隐藏新控制器的面板。
有组合拼写而暂时没有候选行时显示拼写，不伪造候选词；翻页边界等“视图未改变”结果不会再误隐藏。
这些修改的实际客户端组合输入表现仍需更新后实机确认。

## Emoji 候选混排

build 8 在中文模式下支持本地 Emoji 候选混排。例如 `kaixin` 的首选仍是「开心」，
后面出现 😄；`zan`、`aixin`、`xiexie` 可找到对应表情。沿用空格、数字、分页与鼠标选词，
英文模式继续透传。不增加 Shift+E 快捷入口、分类面板或联网查询。

`fetch-dict` 会校验上游 `dict-v2.1.2/msime-others.db` 的大小和 SHA-256，仅提取 Emoji
及拼音映射表，排除符号分类与颜文字。数据包含 1,935 个 Emoji，不代表最新 Unicode 全覆盖；
字体显示取决于系统版本。来源、修改说明和 Unicode/MIT 许可全文随包放在 `Resources/Licenses`。
不改动已有用户词库与学习数据。

候选宽度改为原生字体测量，避免把国旗、肤色和 ZWJ 序列按多个字符累加。
固定样例的彩色原生截图：`designs/qiyan-candidates/emoji-mixed.png`。
引擎、合成事件和模拟文本客户端已测试；build 8 的真实应用输入仍待更新后验收。

## 浏览器地址栏崩溃修复

build 9 修正 IMK 文本替换范围：使用 Foundation 的 `{NSNotFound, 0}`，不再使用
`usize::MAX`。旧值会在 Chromium 的 32 位范围转换中触发强制检查，使浏览器主进程退出。
这是一项统一协议修复，没有 Chrome/Brave/Chromium 特判。

同时拒绝无效或溢出的文档选区，规范 RTL 光标矩形；IMK 关闭阶段不再向旧客户端发送文本。
严格客户端回归与隐藏的真实 `NSTextView` 测试通过，保留 Emoji 混排和已有上屏规则。
资料、范围约定、测试与实机验收边界见 [`docs/macos-text-client.md`](docs/macos-text-client.md)。

## 中文输入时的标点设置

build 10 在现有输入法菜单中增加两个单选项：**「中文输入时使用中文标点」**（默认）与
**「中文输入时使用英文标点」**。语言模式和标点偏好相互独立，按 Shift 切换语言不会重置偏好。

| 偏好 | 中文输入模式 | 英文输入模式 |
| --- | --- | --- |
| 中文标点 | `，。？！：；（）“”` | 原始英文标点 |
| 英文标点 | `,.?!:;()"` | 原始英文标点 |

正在组字时按标点，先按当前页高亮候选完成整段，再输出标点，例如 `nihao` + `,` →
`你好，` 或 `你好,`。复用 MSIME 标点映射与引号交替，不强制改成首屏候选，也不丢弃尚未
转换的后半段；Emoji 候选仍可上屏。中文标点不意味着把英文字母、数字或空格也转成全角。

- 有候选时 `-` / `[` 上一页，`=` / `+` / `]` 下一页；空闲时按标点偏好处理。
- 拼音中的 `'`、微软双拼的 `;`、引擎识别的网址符号优先作为拼写，不误转成标点。
- Shift 组合使用实际字符（如 `!`、`?`、`{`）；Cmd / Ctrl / Option 快捷键仍透传。
- 引号按开／闭交替输出；不新增自动补齐括号或移动光标。
- 不自动猜测数字或应用场景来切换标点；需要英文标点时可明确选择。

选择跨应用生效，保存于 `~/Library/Application Support/app.qiyan.ime/settings.json`
（`QIYAN_USER_DATA` 覆盖时跟随该目录），重启后保留。只在明确选择时原子保存；保存失败
保持原选择，读取损坏设置时记录简短诊断并使用默认值，不在读取时覆盖文件。不修改系统
输入源偏好或学习数据。正在组字时切换标点偏好不清空拼写、候选页或有效的点击版本。

真实 MSIME、合成 NSEvent、原生菜单和隐藏 NSTextView 回归通过；实际应用的 IMK/IPC
输入与菜单操作仍需安装 build 10 后验收。

## 候选导航

build 11 保持横排候选栏，右侧增加低强调页码 `1 / 8`：

| 按键 | 中文组字且有候选时 |
| --- | --- |
| `-` / `[` / Page Up | 上一页 |
| `=` / `+` / `]` / Page Down | 下一页（`=` 无需按 Shift） |
| `↑` / `↓` | 上一个／下一个候选，越过页边界自动换页 |
| 空格 | 上屏当前高亮候选 |
| 数字 | 上屏当前页对应候选，与高亮位置无关 |

第一页、最后一页及单页边界会消耗导航键，保持候选可见，不循环、不上屏加减号。
翻页高亮该页首项；编辑拼写或退格改变拼写后回到第一页首项。导航不修改拼写，不向客户端
发送文本效果，旧页的候选点击仍校验版本。英文模式和空闲状态不占用导航；Shift+方向/Page
与 Cmd / Ctrl / Option 快捷键透传，左右方向键保留给应用。引擎声明的本地模式/网址/表达式
符号优先作为输入，不被当作候选翻页。

部分浏览器 Web 表单激活后不能中文输入的调查与已核实案例见
[`docs/web-input-investigation.md`](docs/web-input-investigation.md)；提供本地对照页
`designs/qiyan-web-input/probe.html`。尚未得到具体字段的真实复现，不能将已选择中文或
模拟客户端通过当作该浏览器问题已修复。

## 浏览器中的中英切换

build 12 增加 **Shift+Space** 备用切换键，沿用同一中英状态机。部分 Chromium 网页文本
客户端没有把裸 Shift 的 `flagsChanged` 转交给 IMK，但会处理 Space 的 keyDown；这时可用
Shift+Space，不必先去地址栏切换。其他客户端的单独 Shift 与输入法菜单继续保留。

- 中文／英文模式下都能切换。切换本身不插入空格；普通空格仍选择候选或透传。
- 有未完成拼写时按原文提交后切换，不悄悄选中候选，也不丢字；标点偏好保持不变。
- 释放 Shift 不再触发第二次切换；长按的重复事件只消耗，不反复切换或漏出空格。
- Cmd / Ctrl / Option + Shift+Space 不拦截；不增加默认全局键盘钩子，不要求新的辅助功能权限。
- 原生菜单提示更新为「Shift / Shift+Space 切换中英文」。

在用户指定的 DeepSeek Harness 网页上，已用安装的 build 10 验证：Shift+Space 能经 IMK
完成组字候选上屏，确认该按键的文本输入通路。build 12 的新切换行为通过了合成事件、真实
MSIME 与原生模拟客户端回归，但仍需安装后复测「英文 → 中文 → 英文 → 中文」；不能将旧版
事件通路验证当作新版端到端验收。未自动安装、切换系统输入源或发送测试消息。

## 输入操作与诊断

build 6 只使用 `handleEvent:client:` 接收事件，不再混用文本/keybinding 回调，也不设置空的
`InputMethodServerDelegateClass`。控制器在激活或首次真实按键时准备会话；失败只报告一次，
不吞掉快捷键，也不把客户端缺少方法当作已经上屏。光标定位使用 IMK 的当前 inline/selection
接口，必要时用合法的 `selectedRange` 回退，不再把 NSNotFound 当作字符位置。

- 默认中文。**单独按下并释放 Shift** 或 **Shift+Space** 切换中英文；其他 Shift+字母、
  修饰键快捷键与 Shift+鼠标不切换。网页若收不到裸 Shift，可用 Shift+Space。
- 切换时将未完成的拼写按原文提交，防止丢字；英文模式让原始按键交给应用处理。
- 输入法菜单提供「中文输入 / 英文输入」及当前模式勾选。已有品牌图标保持不变，
  不添加额外菜单栏图标，也不修改系统的输入源选择。
- 语言状态在宿主进程内跨客户端保留，进程重启后默认中文；候选和预编辑不跨焦点保留。
- 空格/数字选候选，Enter 提交原文，Esc 取消；客户端请求确认组字时提交高亮候选。

更新后可用这条只读命令区分“已启用”与“当前已选中”：

```sh
"/Library/Input Methods/Qiyan.app/Contents/MacOS/qiyan-inputmethod" --current-input-source
```

它查询系统输入源；栖言内部的中英文状态看输入法菜单，不等同于切换系统输入源。
启动、控制器创建/激活、会话准备、首次事件、模式变更及关闭计数通过 NSLog 写入统一日志，
不记录按键内容、预编辑、候选或提交文本：

```sh
log show --last 5m --style compact --predicate 'process == "qiyan-inputmethod" AND eventMessage CONTAINS "Qiyan:"'
```

原生管线测试使用合成 NSEvent 和 Objective-C 模拟文本客户端，词库/学习数据放在临时目录；
不向真实应用发送按键，不切换输入源，不修改系统安装。

```sh
QIYAN_MSIME_RESOURCES=data/msime-dictionary cargo test --locked -p qiyan-macos --test input_pipeline
```

## 开发

```sh
# 不需要注册输入源，直接看候选面板的真实渲染
cargo build -p qiyan-macos
./target/debug/qiyan-inputmethod --preview

# 单元测试（核心规则、NSH 组件）
cargo test --workspace

# 真实引擎集成测试
QIYAN_MSIME_RESOURCES=data/msime-dictionary cargo test -p qiyan-msime
```

环境变量：

| 变量 | 作用 |
| --- | --- |
| `QIYAN_MSIME_RESOURCES` | 覆盖词库目录（默认用 bundle 内 `Resources/EngineResources`） |
| `QIYAN_USER_DATA` | 覆盖学习数据目录（默认 `~/Library/Application Support/app.qiyan.ime`） |
| `RUST_LOG` | 日志级别，例如 `RUST_LOG=debug` |

## 设计要点

- **单一状态机**：引擎拥有组字状态，`qiyan-core` 只决定动作含义、分页与当前高亮，界面只渲染
  快照。
- **有序效果**：一次按键产出 `SetMarked` / `ClearMarked` / `Insert` 的有序列表，宿主按序执行。
- **候选版本校验**：点击携带 `session + revision + page`，过期点击被拒绝，不会提交错行。
- **面板时序**：NSH 的嵌入视图必须在可见窗口中才会挂载，因此候选面板在第一条快照出现时按光标
  位置创建、先 `orderFront` 再 `load`。
- **线程边界**：IMK 回调与引擎在主线程串行；NSH 在自己的引擎线程渲染；点击经 `DispatchQueue.main`
  回到主线程执行。
- **非激活窗口**：`NSPanel` + `Borderless` + `NonactivatingPanel`，`canBecomeKey` 由窗口类型与
  `becomesKeyOnlyIfNeeded` 保证不会抢走目标应用的焦点。

更多背景见 `docs/architecture.md`。

## 状态

已完成：

- 真实 MSIME 引擎：全拼/双拼、候选、选择、退格、取消（4 项集成测试）
- 会话层：分页映射、过期点击、效果顺序、配置切换及中英文状态测试
- NSH 候选组件：无界面测试（渲染 + 点击回报）
- InputMethodKit 宿主及文本客户端代码、候选面板（面板渲染经实机截图验证）
- 共享产品标识、打包校验、系统安装、LaunchServices 清理和分阶段注册诊断
- 单一 IMK 事件入口、Shift 单键中英切换、原生菜单状态与生命周期诊断
- 原生按键 → 真实引擎 → 模拟文本客户端的预编辑、上屏、取消和快捷键测试

未完成 / 未验证：

- build 6 在真实应用中的端到端打字、中英切换与菜单操作实机验收
- 设置应用、主题编辑、词库导入回滚
- release 性能基线（冷启动、逐键 P95/P99、内存）
