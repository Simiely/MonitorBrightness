# MTT VDD 独立安装包

> 这是**可选附录**，不属于 MonitorBrightness 主程序。  
> 只有需要「隐藏所有物理屏、只留虚拟屏」时才需要安装。

主程序 v2.04.0 保持精简，不包含 71MB 的虚拟显示器驱动，也不负责安装。
本目录单独打包成 `VDD-Setup-v1.0.0.zip`，需要时下载运行即可。

## 它做什么

- 校验离线包 `VDD.Control.25.7.23.zip`（大小 + SHA256）。
- 通过包内 `devcon.exe` 安装 `Root\MttVDD` 设备节点。
- 安装后尝试 `DisplaySwitch /extend`，恢复物理屏，避免安装阶段黑屏。
- 写 `C:\VirtualDisplayDriver\vdd_settings.xml`；已存在则保留，带 BOM 会去 BOM 重写。
- 幂等：注册表里已有 `Root\MttVDD` 实例时跳过安装，不会产生第二块 800×600 虚拟屏。
- 不联网、不改 Sunshine 配置、不删除用户已有配置。

## 使用

1. 解压 `VDD-Setup-v1.0.0.zip` 到任意目录（路径可以有空格）。
2. 双击 `安装虚拟显示器.cmd`，允许 UAC。
3. 安装完成后打开 MonitorBrightness，勾选要断开的物理屏，点「熄灭屏幕」。
   Windows 会把虚拟屏接任为最后一块屏，物理屏可以全部离开拓扑。
4. 日志在 `%ProgramData%\MonitorBrightness\vdd-install.log`。

## 卸载 / 恢复

如果安装后黑屏：

1. 按 `Win+P` 选「扩展」；
2. 仍不恢复，重启电脑，或到设备管理器卸载 `Virtual Display Driver`；
3. 运行 `DisplaySwitch.exe /extend` 可把物理屏接回。

## 构建

```bash
python make_installer_zip.py \
  --package /path/to/VDD.Control.25.7.23.zip \
  --out ../VDD-Setup-v1.0.0.zip
```

`VDD.Control.*.zip` 不进 Git（71MB）；构建时从 `VirtualDrivers/Virtual-Display-Driver`
Release `25.7.23` 下载，SHA256 必须匹配 `manifest.json`。

## 与 sunshine-lan-streaming 的关系

两边使用同一个上游驱动、同一个版本/哈希和同一条 `devcon install Root\MttVDD` 命令。
本安装包先检查注册表，已由 Sunshine 安装过则直接跳过；后续 Sunshine 侧也会加同样检测。
