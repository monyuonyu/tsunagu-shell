**日本語** | [English](README.en.md) | [简体中文](README.zh-CN.md)

# tsh（つなぐシェル）

SSH とリモートデスクトップの代わりに、自分の機械どうしをつなぐ小さな道具です。命令を動かし、ファイルを送り、画面を見て操作できます。

```
tsh box -- uname -a      # 命令を 1 つ
tsh cp a.txt box:docs/   # ファイルを送る
tsh --view box           # 画面を開く
```

- 実行ファイル 1 つで、つなぐ側にも待つ側にもなる（Linux・Windows）
- 線が切れても続く端末と命令（`--keep`）
- 量子コンピューターに備えた暗号を、今の暗号と重ねて使う

> **実験的なものです。家の中か VPN の内側だけで使ってください。**
> 暗号の手順は自作で、専門家の監査は受けていません。大事な用途には OpenSSH を。

[ダウンロード](https://github.com/monyuonyu/tsunagu-shell/releases)・[入れ方と使い方](docs/guide.md)・[通信の手順](docs/protocol.md)

BSD 3-Clause。Teleport の `tsh` とは関係ありません。
