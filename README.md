# tsh（つなぐシェル）

SSH とリモートデスクトップの代わりに、自分の機械どうしで命令とファイルを送り、画面を見て操作する小さな道具です。1 つの実行ファイルが、つなぐ側にも待つ側にもなります。Rust で書き、外部のライブラリは使っていません。

> **実験的なものです。インターネットに直接出さず、家の中か VPN（WireGuard など）の内側だけで使ってください。**
> 暗号の部品と手順は自作で、人間の専門家による監査は受けていません。大事な用途には OpenSSH を使ってください。

*Experimental SSH-like tool for running commands and copying files between your own machines. Post-quantum + classical hybrid handshake, no third-party crates. The cryptography is home-made and has **not** been independently audited: use it only inside a LAN or VPN. Messages and docs are in Japanese. Not related to Teleport's `tsh` or Tiny SHell.*

Teleport の `tsh`、Tiny SHell とは関係ありません。

## できること
- 命令を 1 つ動かす（出力・誤りの出力・終わりの番号・標準入力がそのまま通る）
- 端末として入る（待つ側が Linux のとき）
- ファイルを写す（途中で切れても半端な物を残さない）
- 相手の側の番号を手元で開く（`-L`）、相手を SOCKS5 の出口にする（`-D`）
- 登録していない相手には何も返さず切る
- 相手の画面を見て操作する（下の「画面」）。文字・ファイル・画像のコピーと、音も

| | つなぐ側 | 待つ側 |
|---|---|---|
| Linux（x86_64） | 命令・端末・ファイル | 命令・端末・ファイル |
| Windows（x86_64） | 命令・ファイル | 命令（PowerShell）・ファイル。端末としてはまだ入れない |

相手の側から手元へ向ける受け渡し（`-R`）は、両方の機械に v0.5.0 以降が要ります。

## 入れ方
[Releases](https://github.com/monyuonyu/tsunagu-shell/releases) から取り、`SHA256SUMS` と照らし合わせます。Linux 版は静的リンクなので、そのまま動きます。

```
sha256sum -c SHA256SUMS --ignore-missing
install -m 755 tsh-v0.5.0-linux-x86_64 ~/.local/bin/tsh
```

配布物は、このリポジトリの GitHub Actions がソースから組み立てた物です。どのコミットから作られたかは、次で確かめられます。

```
gh attestation verify tsh-v0.5.0-linux-x86_64 -R monyuonyu/tsunagu-shell
```

このリポジトリは 2026-12-28 に `tsunagu-tsh` から `tsunagu-shell` へ名前を変えました（tsh は tsunagu shell の略です）。v0.4.0 までの配布物は前の名前のときに作った物なので、`-R monyuonyu/tsunagu-tsh` で確かめます。

Windows 版は署名が無いので、SmartScreen の警告が出たり、止められたりすることがあります。遠隔操作のソフトなので、ウイルス対策ソフトが疑わしいと判定することもあります。

## 使い方
待つ側で、家の中か VPN の番地を指定して待ちます。**起こした人の権限で、登録した相手の命令が何でも動きます。**

```
tsh --serve 192.0.2.10:7412
```

別の端末で、お互いの鍵を交換します。この鍵は人に見られてもかまいません（SSH の公開鍵と同じ考え方です）。

```
待つ側$   tsh --serve-key                      # 出た 1 行をつなぐ側へ
つなぐ側$ tsh --add box 192.0.2.10:7412 'tsh1 …'  # 出た「tsh --allow …」を待つ側で打つ
```

あとはつなぐだけです。

```
tsh box                      # 端末として入る
tsh box -- uname -a          # 命令を 1 つ
tsh cp a.txt box:docs/       # 送る
tsh cp box:docs/a.txt .      # もらう
tsh cp -r 写真 box:docs/      # フォルダーごと（もらうときも -r）
tsh box -L 8080:localhost:80 # 手元の 8080 番を、相手から見た localhost:80 へ（止めるまで続く）
tsh box -D 1080              # 手元の 1080 番を SOCKS5 の出口に（通信は相手の機械から出る）
tsh box -R 9000:localhost:80 # 相手の機械の中の 9000 番を、手元から見た localhost:80 へ
tsh --list                   # 登録の一覧
tsh --remove 名前             # 取り消す（使っている最中でも切れる）
```

登録のコードと 6 桁の番号で登録する方法もあります（`tsh --pair 名前`）。Windows で `--serve … --limited` とすると、管理者の権限を捨てて待ちます。

鍵と一覧は、Linux は `~/.config/tsh`、Windows は `%LOCALAPPDATA%\tsh` にあります（`TSH_DIR` で変えられます）。

## 画面（試作）
| | 見る側 | 見せる側 |
|---|---|---|
| Linux（x86_64） | X11 か XWayland の窓 | GNOME（Wayland）だけ |
| Windows（x86_64） | 窓 | Windows 11 で確かめています |

見せる側で待ち、お互いの鍵を交換します。命令の登録とは別です。**登録した相手は、画面の前にいる人と同じことができます。**

```
見せる側$ tsh --desk --listen 192.0.2.10:7411
見せる側$ tsh --desk --key --text                      # 出た 1 行を見る側へ
見る側$   tsh --key                                    # 出た 1 行を見せる側へ
見せる側$ tsh --desk --allow 'tsh1 …' --as 見る側の名前 --text
見る側$   tsh --screen box 192.0.2.10:7411 'tsh1 …'
見る側$   tsh --view box                               # 引数なしの tsh なら、相手の一覧の窓
```

- 絵は、動きが多いときは H.264 か H.265（機械の回路を使います）、ふだんは変わった所だけの JPEG で送ります。配布の Linux 版は静的リンクなので回路を使えず、JPEG だけです。使うときは手元で組み立ててください
- Ctrl＋Alt＋Enter で全画面、Ctrl＋Alt＋M で音を出す・止める
- ブラウザから見る口（`--serve … --web … --show`）もありますが、説明はまだ書いていません

## フォルダーの受け渡しの注意
- 両方の機械に v0.4.0 以降が要ります
- 先が今あるフォルダーなら、その中に元と同じ名前で入ります。無ければ、その名前で作ります
- 同じ名前のファイルは入れ替えます。先にしか無い物は消しません
- リンクは写しません。写せなかった物は名前を出し、終わりの番号を 1 にします
- 途中で切れたら、そこまでに写した分は残ります。続きからではなく、はじめから写し直します
- 日付はファイルだけ写します。権限は Linux どうしのときだけ写ります

## ポートの受け渡しの注意
- 両方の機械に v0.3.0 以降が要ります
- 番地を書かなければ、手元の機械からだけ使えます（127.0.0.1）。`-L '*:8080:…'` と書くと、同じ網のだれでも使えるようになります
- 登録した相手は、待つ側の機械から届く所ならどこへでもつなげます。つないだ先は、待つ側の記録に残ります
- AdGuard for Windows の「localhost をフィルタリングする」が入っていると、同じ機体の中の通信が途中で切れることがあります（[報告](https://github.com/AdguardTeam/AdguardForWindows/issues/6407)）。その設定を切ると直ります

## 知っておいてほしいこと
- 登録した相手は、待つ側を起こした人と同じことができます。盗まれた機械の鍵は、取り消すまで使えます
- 待つ側は、動かした命令を `serve/log.txt` に残します。命令の中に秘密を書かないでください
- 両方の時計が 120 秒より違うと、つながりません
- 通信の量と間合いは隠しません

## 暗号と確かめたこと
ML-KEM-1024 と X25519、ML-DSA-87 と Ed25519 を重ね、ChaCha20-Poly1305 で送ります。相談して弱い方式へ下げる仕組みはありません。手順は [docs/protocol.md](docs/protocol.md)、ProVerif による手順の検証は [proof/](proof/) にあります。証明の対象は手順で、このコードそのものではありません。

別の AI に攻撃役をさせる検査は、1 回目で見つかった問題を直しましたが、2 回目は終わっていません。

このソフトは、AI（Claude）に書かせて、本人が使いながら作っています。

## 作り方と試験
```
cargo build --release -p tsunagu-shell
cargo test --release
python3 test/tsh_test.py        # Linux。この機体の中だけで通しの試験
python test/win_loop_test.py tsh.exe   # Windows。同じく、この機体の中だけ
python3 test/fwd_test.py [tsh]  # ポートの受け渡し。Linux・Windows 共通
python3 test/dir_test.py [tsh]  # フォルダーの受け渡し。同じく共通
```
Windows 版は `--target x86_64-pc-windows-gnu`（MinGW が要ります）、配布の Linux 版は `--target x86_64-unknown-linux-musl` です。

## ライセンス
BSD 3-Clause（[LICENSE](LICENSE)）

このリポジトリの中身は、手元の開発用のリポジトリから道具で作っています。直してほしい所は Issue で知らせてください。
