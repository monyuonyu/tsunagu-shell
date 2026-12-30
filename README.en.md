[日本語](README.md) | **English** | [简体中文](README.zh-CN.md)

# tsh (tsunagu shell)

A small tool to connect your own machines, in place of SSH and remote desktop: run commands, copy files, see and use the screen.

```
tsh box -- uname -a      # run a command
tsh cp a.txt box:docs/   # send a file
tsh --view box           # open the screen
```

- One program is both ends, on Linux and Windows
- Terminals and commands that go on when the line breaks (`--keep`)
- Post-quantum cryptography on top of today's

> **This is an experiment. Use it only inside your home network or a VPN.**
> The protocol is home-made and hasn't been audited. For anything that matters, use OpenSSH.

[Download](https://github.com/monyuonyu/tsunagu-shell/releases) · [Guide](docs/guide.md) and [protocol](docs/protocol.md) (Japanese, as are its messages)

BSD 3-Clause. Not related to Teleport's `tsh`.
