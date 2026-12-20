# 栖言输入法（Qiyan）

macOS 上从零实现的独立输入法：InputMethodKit 宿主、MSIME 引擎与 NSH 候选界面全部由 Rust
编写，不包含 Objective-C / Swift 源码。

当前进度：真实引擎、会话层和 NSH 候选面板已有测试；build 5 的系统安装、登记、显示名和图标
已通过用户实机验收。**P1 尚未完成**：当前实际打字仍直接输出英文，中英文切换和 IMK 预编辑、上屏
链路尚未验收，不能以登记成功代替输入功能正常。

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
- 会话层：17 项单元测试（分页映射、过期点击、效果顺序、配置切换）
- NSH 候选组件：无界面测试（渲染 + 点击回报）
- InputMethodKit 宿主及文本客户端代码、候选面板（面板渲染经实机截图验证）
- 共享产品标识、打包校验、系统安装、LaunchServices 清理和分阶段注册诊断

未完成 / 未验证：

- 真实应用中的端到端打字：用户反馈仍直接输出英文，IMK 宿主与按键处理链路待排查
- 中英文状态切换及状态显示（当前尚未实现产品级切换）
- 中英切换快捷键、设置应用、主题编辑、词库导入回滚
- release 性能基线（冷启动、逐键 P95/P99、内存）
