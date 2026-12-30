**日本語**

# tsh（つなぐシェル）

SSH とリモートデスクトップの代わりに、自分の機械どうしで命令とファイルを送り、画面を見て操作する小さな道具です。1 つの実行ファイルが、つなぐ側にも待つ側にもなります。Rust で書き、外部のライブラリは使っていません。

> **実験的なものです。インターネットに直接出さず、家の中か VPN（WireGuard など）の内側だけで使ってください。**
> 暗号の部品と手順は自作で、人間の専門家による監査は受けていません。大事な用途には OpenSSH を使ってください。

*Experimental SSH-like tool for running commands and copying files between your own machines. Post-quantum + classical hybrid handshake, no third-party crates. The cryptography is home-made and has **not** been independently audited: use it only inside a LAN or VPN. Messages and docs are in Japanese. Not related to Teleport's `tsh` or Tiny SHell.*

Teleport の `tsh`、Tiny SHell とは関係ありません。

## できること
- 命令を 1 つ動かす（出力・誤りの出力・終わりの番号・標準入力がそのまま通る）
- 端末として入る
- ファイルやフォルダーを写す（途中で切れても半端な物を残さない）
- 番号の受け渡し: 相手の側の番号を手元で開く（`-L`）、手元の先を相手の側に開く（`-R`）、相手を SOCKS5 の出口にする（`-D`）
- 相手の画面を見て操作する。文字・ファイル・画像のコピーと、音も
- 登録していない相手には何も返さず切る

実行ファイルは、Linux 用と Windows 用の 1 つずつです。つなぐ側にも、待つ側にもなります。動画の回路・音・日本語入力の係などは、動かしたときに使えるかを確かめ、使えなければ使わずに動きます。

| | 命令・端末・ファイル | 画面を見る | 画面を見せる |
|---|---|---|---|
| Linux（x86_64、glibc 2.28 以降） | ○ | X11 か XWayland のある机 | GNOME の Wayland だけ |
| Windows 10 1809 以降・11（x86_64） | ○ | ○ | ○ |

確かめた機械は、Ubuntu 24.04（Intel の GPU）と Windows 11（AMD の GPU）です。命令とファイルは、ほかに Ubuntu 20.04・Debian 11/12・Fedora・Arch Linux・openSUSE・AlmaLinux 8 の箱の中でも確かめました。画面が何枚かある机は、仮想の画面 3 枚で確かめました（Ubuntu 22.04/24.04・Debian 13・Fedora・Arch Linux、Windows Server 2022/2025）。NVIDIA の GPU は、Linux の Tesla T4 で動画の圧縮まで確かめました。AMD の GPU の Linux、NVIDIA の GPU の Windows、Windows 10、本物のモニターを 2 枚以上つないだ機械は、まだ確かめていません。

## 入れ方
[Releases](https://github.com/monyuonyu/tsunagu-shell/releases) から取り、`SHA256SUMS` と照らし合わせます。Alpine のような musl の Linux では動きません。

```
sha256sum -c SHA256SUMS --ignore-missing
install -m 755 tsh-v0.8.0-linux-x86_64 ~/.local/bin/tsh
```

配布物は、このリポジトリの GitHub Actions がソースから組み立てた物です。どのコミットから作られたかは、次で確かめられます。

```
gh attestation verify tsh-v0.8.0-linux-x86_64 -R monyuonyu/tsunagu-shell
```

このリポジトリは 2026-12-28 に `tsunagu-tsh` から `tsunagu-shell` へ名前を変えました（tsh は tsunagu shell の略です）。v0.4.0 までの配布物は前の名前のときに作った物なので、`-R monyuonyu/tsunagu-tsh` で確かめます。

Windows 版は署名が無いので、SmartScreen の警告が出たり、止められたりすることがあります。遠隔操作のソフトなので、ウイルス対策ソフトが疑わしいと判定することもあります。

## 使い方
待つ側で、家の中か VPN の番地を指定して待ちます。**起こした人の権限で、許した相手の命令が何でも動きます。** 画面も見せるなら、もう 1 つ起こします。

```
待つ側$   tsh --serve 192.0.2.10:7412             # 命令・ファイル
待つ側$   tsh --desk --listen 192.0.2.10:7411     # 画面
```

登録は 1 回で、命令と画面の両方に効きます。お互いの鍵を交換します。この鍵は人に見られてもかまいません（SSH の公開鍵と同じ考え方です）。

```
待つ側$   tsh --serve-key                         # 出た 1 行をつなぐ側へ
つなぐ側$ tsh --add box 192.0.2.10:7412 'tsh1 …'     # 出た「tsh --allow …」を待つ側で打つ
```

あとはつなぐだけです。命令は 7412 番、画面は 7411 番を組で使います（どちらかで登録すれば、もう一方は読み替えます）。

```
tsh box                      # 端末として入る
tsh box -- uname -a          # 命令を 1 つ
tsh --view box               # 画面を開く（引数なしの tsh なら、相手の一覧の窓）
tsh box --keep 仕事           # 離れても残る端末に入る（tmux のように、続きから戻れる）
tsh box --keep build -- make # 線が切れても続く形で、命令を動かす
tsh cp a.txt box:docs/       # 送る
tsh cp box:docs/a.txt .      # もらう
tsh cp -r 写真 box:docs/      # フォルダーごと（もらうときも -r）
tsh box -L 8080:localhost:80 # 手元の 8080 番を、相手から見た localhost:80 へ（止めるまで続く）
tsh box -R 9000:localhost:80 # 相手の機械の中の 9000 番を、手元から見た localhost:80 へ
tsh box -D 1080              # 手元の 1080 番を SOCKS5 の出口に（通信は相手の機械から出る）
```

登録の世話をする命令です。

```
待つ側$   tsh --list                              # 登録した端末と、できること（画面・命令）
待つ側$   tsh --commands 名前か番号 off              # 命令をやめて、画面だけにする（on で許す）
待つ側$   tsh --remove 名前か番号                    # 取り消す（使っている最中でも切れる）
待つ側$   tsh --desk --allow 'tsh1 …' --as 名前 --text   # はじめから画面だけで登録する
つなぐ側$ tsh --forget 名前                        # 行き先の一覧から消す
```

登録のコードと 6 桁の番号で登録する方法もあります（`tsh --pair 名前`）。Windows で `--serve … --limited` とすると、管理者の権限を捨てて待ちます。

行き先と自分の鍵は、Linux は `~/.config/tsh`、Windows は `%LOCALAPPDATA%\tsh` にあります。登録した端末の名簿は、Linux は `~/.local/share/tsunagu`、Windows は `%LOCALAPPDATA%\tsunagu` です。`TSH_DIR` を指定すると、全部をその中に置きます。

v0.4.0 までに登録した端末がある機械は、前の形（命令だけの名簿）のまま動きます。`tsh --share` と打つと 1 つの形に移ります。画面の名簿に無い端末は引き継げないので、登録し直してください。

## 画面についての注意（試作）
- **画面を許した相手は、その画面の前にいる人と同じことができます。** 「画面だけ」は、命令の口を使えないという意味で、できることが少ないという意味ではありません
- 携帯では「その他」の「全画面」で、アドレスの行と下の列をしまえます。右下の丸いつまみで、下の列を出し入れします（つまみは引きずって動かせます）
- 相手の画面が 2 枚以上あるときは、はじめは主の画面が映ります。上の端の帯の「画面 1・2・3」「全部」か、Ctrl＋Alt＋数字（0 で全部）で切り替えます。携帯では、下に出る列で選びます。見ている間に抜き差ししても切れません（見せる側も見る側も v0.6.0 以降）
- 絵は、動きが多いときは H.264 か H.265、ふだんは変わった所だけの JPEG で送ります。動画は画像処理の回路が使えるときだけで、使えない機械では JPEG だけで動きます。Linux では、Intel・AMD は libva、NVIDIA はドライバー（470 以降）に付いてくる NVENC を使います。AMD の GPU では Mesa 24.3 以降が要るはずです。NVIDIA の Linux で見る側になるときは、JPEG で受け取ります
- Ctrl＋Alt＋Enter で全画面（窓に戻るのも同じ）、Ctrl＋Alt＋M で音を出す・止める
- Linux の一覧の窓には、日本語の字（IPA フォントか、可変でない Noto Sans CJK）が要ります。無くても `tsh --view 名前` は使えます
- キーは、日本語の鍵盤では「どのキーか」、ほかの鍵盤では記号を「字」で送ります。Ctrl と記号の組み合わせは、相手の鍵盤の並びによって違うキーになることがあります

## 残る端末と命令（--keep）
- 両方の機械に v0.8.0 以降が要ります。`--keep` の後ろは、好きな呼び名です
- 端末は Ctrl＋] で離れます。中で動いている物は続き、同じ命令で戻れます。ほかの機械から入ることも、2 か所から同時に見ることもできます。画面の分割はありません
- 命令は、線が切れると自分でつなぎ直し（30 分まで）、出力の続きと終わりの番号を受け取ります。Ctrl＋C は見るのをやめるだけです。打つ物（標準入力）は渡せません
- 携帯などのブラウザから命令を打つときは、いつも残る端末になります。画面を閉じたり電波が切れたりしても、開き直せば続きからです。ほかの機械で残した物があるときは、選ぶ一覧が出ます
- `tsh box --keeps` で一覧、`tsh box --stop 呼び名` で止めます。終わった物は、これで記録が消えます（放っておいても、終わって 7 日より後に片づきます）
- 待つ側の tsh を止めても続きます。機械の電源を切ると消えます。Windows で `--limited` を付けて待つときと、Linux の systemd の係（`KillMode=process` にしていないとき）は、待つ側と一緒に止まります
- 出力は、待つ側の本人のフォルダーに記録されます（1 つ 64 MB まで。超えると古い方から捨てます）
- 登録を取り消した端末からは見られなくなりますが、その端末が残した命令は動き続けます。`--keeps` で確かめて止めてください

## フォルダーの受け渡しの注意
- 両方の機械に v0.4.0 以降が要ります
- 先が今あるフォルダーなら、その中に元と同じ名前で入ります。無ければ、その名前で作ります
- 同じ名前のファイルは入れ替えます。先にしか無い物は消しません
- リンクは写しません。写せなかった物は名前を出し、終わりの番号を 1 にします
- 途中で切れたら、そこまでに写した分は残ります。続きからではなく、はじめから写し直します
- 日付はファイルだけ写します。権限は Linux どうしのときだけ写ります

## ポートの受け渡しの注意
- 両方の機械に v0.3.0 以降が要ります（`-R` は v0.5.0 以降）
- 番地を書かなければ、手元の機械からだけ使えます（127.0.0.1）。`-L '*:8080:…'` と書くと、同じ網のだれでも使えるようになります
- 登録した相手は、待つ側の機械から届く所ならどこへでもつなげます。つないだ先は、待つ側の記録に残ります
- AdGuard for Windows の「localhost をフィルタリングする」が入っていると、同じ機体の中の通信が途中で切れることがあります（[報告](https://github.com/AdguardTeam/AdguardForWindows/issues/6407)）。その設定を切ると直ります

## 知っておいてほしいこと
- 登録した相手は、待つ側を起こした人と同じことができます。盗まれた機械の鍵は、取り消すまで使えます
- 待つ側は、動かした命令を `serve/log.txt` に残します。命令の中に秘密を書かないでください
- 両方の時計が 120 秒より違うと、つながりません
- 通信の量と間合いは隠しません

## 暗号と確かめたこと
ML-KEM-1024 と X25519、ML-DSA-87 と Ed25519 を重ね、ChaCha20-Poly1305 で送ります。相談して弱い方式へ下げる仕組みはありません。手順は [docs/protocol.md](protocol.md)、ProVerif による手順の検証は [proof/](../proof/) にあります。証明の対象は手順で、このコードそのものではありません。

別の AI に攻撃役をさせる検査は、1 回目で見つかった問題を直しましたが、2 回目は終わっていません。

このソフトは、AI（Claude）に書かせて、本人が使いながら作っています。

## 作り方と試験
Rust 1.89 以降が要ります。よその部品（クレート）は使っていません。

```
cargo build --release -p tsunagu-shell
cargo test --release
python3 test/tsh/tsh_test.py        # Linux。この機体の中だけで通しの試験
test/demo.sh && python3 test/tsh/one_book_test.py   # Linux。登録と、できることの分け方
python test/windows/win_loop_test.py tsh.exe   # Windows。同じく、この機体の中だけ
python3 test/tsh/fwd_test.py [tsh]  # 番号の受け渡し。Linux・Windows 共通
python3 test/tsh/dir_test.py [tsh]  # フォルダーの受け渡し。同じく共通
```

配布の Linux 版は `tools/build-linux.sh`（Docker が要ります）、Windows 版は x86_64 の Linux の上で `cargo build --release -p tsunagu-shell --target x86_64-pc-windows-gnu`（MinGW が要ります）で作ります。Windows の上での組み立てには対応していません。

## ライセンス
BSD 3-Clause（[LICENSE](../LICENSE)）

このリポジトリの中身は、手元の開発用のリポジトリから道具で作っています。直してほしい所は Issue で知らせてください。
