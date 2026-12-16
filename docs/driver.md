# Driver lab guide / 驱动测试机

仅在获授权的隔离 Windows x64 虚拟机中使用。驱动为 UMDF 2.25 / IddCx 1.2，硬件 ID 为 `Root\LiteDisplay`。自研路径不依赖其他虚拟显示驱动。

The 0.6.1.0 driver is an unsigned lab candidate. Verify the original package with .\driver\check-frozen.ps1 before making a separate lab copy for test signing.

## Build

Preserve a clean copy of any frozen or signed package. Use build.ps1 -ReuseDriver with the extracted driver directory for application-only updates. The commands below create a separate experimental driver.

Run in the repository root. The scripts fetch Microsoft.Windows.WDK.x64 10.0.26100.1, verify the pinned SHA-256, compile the Rust object and C++ UMDF DLL, validate the Universal INF, and generate a catalog with Inf2Cat. The archive is reproducible by procedure. Link and catalog timestamps can change hashes.

```powershell
.\driver\prepare.ps1
.\driver\package.ps1
Expand-Archive .\target\driver.zip .\target\lab-package
```

预构建包已有 driver/package。管理脚本使用微软签名的 DevCon 和 SignTool。开发机的 DevCon 位于 `target\deps\c\tools\10.0.26100.0\x64`，SignTool 位于 Windows SDK 的 x64 bin 目录。工具本身不随项目分发。可用 -Devcon 和 -SignTool 指定测试机上的工具绝对路径。

## Test signing and installation

Run as administrator **inside the disposable guest**. The helper creates a seven-day non-exportable signing certificate, trusts its public certificate in the machine Root and TrustedPublisher stores and returns its thumbprint. Save that thumbprint for cleanup. Only sign a package you built or verified. Do not change Secure Boot, code integrity or boot policy. If policy rejects the package, stop and obtain a compliant signature.

```powershell
$thumb = .\driver\lab-cert.ps1 create -Lab
$thumb
$tools = @{Devcon='C:\WDK\devcon.exe'; SignTool='C:\WDK\signtool.exe'; Lab=$true}
.\driver\manage.ps1 sign @tools -Thumbprint $thumb
.\driver\manage.ps1 install @tools
.\driver\manage.ps1 diagnose
```

指定已存在的合规测试证书时，使用对应的本机证书指纹，跳过证书创建和删除。安装只需执行一次。关闭所有 LiteDisplay 客户端后才运行修复或卸载。修复会更新并重启 LiteDisplay 设备。活动租约可能让 Windows 要求重启。请先关闭客户端，释放所有租约后再试。

```powershell
.\driver\manage.ps1 repair @tools
.\driver\manage.ps1 remove @tools
.\driver\lab-cert.ps1 remove -Lab -Thumbprint $thumb
```

Remove deletes the selected LiteDisplay device and its bound OEM package. If testing upgrades, use `pnputil /enum-drivers` to check for older packages. Only remove individually verified LiteDisplay packages. Inspect `%windir%\INF\setupapi.dev.log` for installation errors. Run `litedisplay screens` from the interactive session to verify topology. No automatic driver installation, boot changes, network service or desktop startup item is required.

公开分发需要独立的微软硬件开发者签名流程、合规审查与硬件验证。实验室证书仅限该测试机，不能作为发行签名。CAT 包含 INF 和 DLL 的摘要，修改任一文件必须重新生成并签名。

[IddCx sample](https://learn.microsoft.com/en-us/samples/microsoft/windows-driver-samples/indirect-display-driver-sample/) · [UMDF reflector](https://learn.microsoft.com/en-us/windows-hardware/drivers/wdf/adding-the-reflector) · [UMDF impersonation](https://learn.microsoft.com/en-us/windows-hardware/drivers/wdf/handling-client-impersonation-in-umdf-drivers)


