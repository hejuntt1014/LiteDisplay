# LiteDisplay 0.6.1.0 驱动签名前核对单

**当前状态：候选文件已锁定，未获微软发行签名。** 供项目所有者和签名负责人审核。不要将私有符号、测试证书或密钥放进用户安装包。

## 询价前先确定

1. **发布渠道**。确认是内部测试、随产品分发还是面向公众通过 Windows Update 发布。微软将 Attestation 列为测试用途，不能用于面向零售用户的 Windows Update 分发。面向该渠道应按 Windows Hardware Compatibility Program（WHCP）评估 HLK 测试及提交。请让服务商书面说明交付哪一类签名、目标系统、渠道、测试报告、退件及重签条款。见[微软驱动签名选项](https://learn.microsoft.com/en-us/windows-hardware/drivers/dashboard/driver-signing-offerings)。
2. **证书与账户**。微软硬件计划账户关联的 EV 证书、提交文件的签名、最终驱动包的签名是不同环节。购买证书本身不能保证驱动通过审核。确认 Partner Center 账户归属和有效注册证书，切勿向服务商发送私钥。见[微软证书要求](https://learn.microsoft.com/en-us/windows-hardware/drivers/dashboard/code-signing-reqs)。
3. **身份与目标系统**。INF 中的 Provider 和 Manufacturer 为 LiteDisplay，设备名 LiteDisplay Device，硬件 ID 为 Root\\LiteDisplay，x64，最低目标 Windows 10 build 19041，版本 0.6.1.0。付款前确认是否需要改成公司全称、指定硬件 ID 或发布方名称。当前硬件 ID 用于根枚举设备；服务商或实验室应核对该设备类型、显示驱动和对应的签名路径是否符合其服务范围。
4. **Win10 风险**。0.6.1.0 已在 Win11 25H2 虚拟机用本地测试签名验证。该版本尚未完成 Win10 复核。若报价覆盖 Win10，建议先在有效许可环境下用本候选包复核一次安装、开屏、取帧和卸载。另见[UMDF 加载路径](https://learn.microsoft.com/en-us/windows-hardware/drivers/wdf/restricting-the-loading-location-of-umdf-drivers)。

## 交付边界

| 文件 | 用途 |
|---|---|
| LiteDisplay.dll、LiteDisplay.inf、LiteDisplay.cat | 三件组成安装包。原始目录文件未签名。请在单独副本中测试。 |
| LiteDisplay.pdb | 本次编译匹配的私有调试符号，可能包含路径、变量与源码信息。按提交要求保密处理。 |
| LiteDisplay-unsigned.cab | 按 Attestation 示例结构准备的未签名候选材料。已展开比对全部四个文件。不是 HLK 测试结果包，不是用户安装包。 |
| frozen.json | 原 DLL、INF、CAT 和 PDB 哈希记录，含接口主版本、硬件 ID 和符号标识。请保留独立可信备份。 |

正式提交应遵循所选通道的要求。微软的 [CAB 示例及提交流程](https://learn.microsoft.com/en-us/windows-hardware/drivers/dashboard/code-signing-attestation) 说明了该类 CAB、目录文件和符号的作用。任何退件整改或文件替换均应重新核对。**没有购买、申请、上传或代签。**

## 日常构建

在完整包根目录操作。源码工作区的冻结包位于 target/rc/package，命令中的 .\driver\package 对应此目录。无需 WDK 或重新生成 CAT 即可复用已锁定的候选文件。普通 SDK 构建只需 Cargo。正式回包请保存到独立只读目录，例如 D:\\Releases\\LiteDisplay，避免被实验室脚本重新签名。

```powershell
cargo build --locked --release
.\driver\check-frozen.ps1 -Package .\driver\package
.\build.ps1 -ReuseDriver .\driver\package
```

收到正式签名文件后，用已安装的微软 SignTool 和以下命令检查并打包。脚本要求 DLL 与 INF 和候选文件逐字节一致，CAT 重新验证签名与成员，签名路径须满足内核策略校验。这一保守检查可能拒绝包含合法嵌入式签名变化的回包，出现差异时应核实微软回包来源、签名及差异，人工复核后单独锁定正式文件，不能简单关掉校验。

```powershell
.\driver\check-frozen.ps1 -Package D:\Releases\LiteDisplay -Signed
.\build.ps1 -ReuseDriver D:\Releases\LiteDisplay -Signed
```

独立维护 SDK、CLI、窗口跟踪、缓存策略和宿主程序时，保留驱动包及其字节内容。不要为了同步应用版本去改 INF 的 DriverVer。直接运行不带参数的 build.ps1 会重新编译驱动并生成新的测试目录文件，不能用来复用正式包。一般构建时间戳和编译器差异也可能改变文件哈希。微软说明见[驱动目录签名](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/release-signing-a-driver-package-s-catalog-file)。

DLL 或 INF、支持的平台、硬件 ID、驱动权限或协议实现一旦改变，应重新审核驱动与签名需求。部分打包商也会独立要求对安装器、EXE 和更新包签名。这些与驱动目录签名分开管理。
