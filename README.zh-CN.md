[日本語](README.md) | [English](README.en.md) | **简体中文**

# tsh（tsunagu shell）

用来连接自己的多台机器的小工具，可代替 SSH 和远程桌面：运行命令、传输文件、查看并操作屏幕。

```
tsh box -- uname -a      # 运行命令
tsh cp a.txt box:docs/   # 发送文件
tsh --view box           # 打开屏幕
```

- 一个可执行文件即可作为连接端或等待端（Linux、Windows）
- 断线后仍会继续的终端和命令（`--keep`）
- 在现有加密之上叠加抗量子加密

> **这是实验性工具，请只在家庭网络或 VPN 内使用。**
> 通信协议为自制，未经专家审计。重要用途请使用 OpenSSH。

[下载](https://github.com/monyuonyu/tsunagu-shell/releases)·[使用说明](docs/guide.md)·[通信协议](docs/protocol.md)（均为日语，提示信息也是日语）

BSD 3-Clause。与 Teleport 的 `tsh` 无关。
