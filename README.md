# SolunaRemote

SolunaRemote 是一款面向局域网的远程桌面工具，支持 Windows 和 macOS。两台电脑使用同一个应用，通过设备 ID 和访问密码连接，无需单独安装远程桌面服务端或客户端。

## 功能

- 使用 9 位设备 ID 和访问密码连接，支持临时密码和固定密码。
- 远程查看和操作桌面，支持键盘、鼠标和音频。
- 调整分辨率、帧率、码率、编码和窗口模式。
- 保存最近连接和设置；开启远程协助后，下次打开应用时可自动恢复。
- 无需账号，设备和设置保存在本机。

## 使用方法

1. 在两台电脑上打开 SolunaRemote，并确保它们的局域网能够互相访问。
2. 在被控电脑上开启「允许远程协助」，查看设备 ID 和访问密码。
3. 在控制电脑上输入对方的设备 ID 和访问密码，点击「连接」。
4. 关闭远程窗口或按 `Ctrl + Alt + F12` 结束连接。

临时密码会在应用重启时刷新。手动关闭远程协助会取消下次自动恢复；应用不会随系统自动启动。

Windows 可能需要管理员权限配置防火墙。macOS 可能需要在系统设置中授予屏幕录制、辅助功能和本地网络权限，并允许应用接收传入连接。

## 使用范围

当前版本仅支持局域网连接，不支持公网直连、NAT 穿透或云中转。请使用难以猜测的访问密码，并只在可信网络中开启远程协助。

## 开源组件与许可

本项目使用 [Sunshine](https://github.com/SunshineStream/Sunshine) 和 [moonlight-common-c](https://github.com/moonlight-stream/moonlight-common-c) 等开源组件。项目许可见 [LICENSE](LICENSE)，第三方许可及分发说明见 [THIRD-PARTY-NOTICES](host/THIRD-PARTY-NOTICES.txt)，隐私说明见 [PRIVACY.md](PRIVACY.md)。
