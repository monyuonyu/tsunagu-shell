#!/bin/bash
# アイコンの絵（svg）から、使う大きさの png と ico を作り直す。絵を直したときだけ。Chrome と ImageMagick が要る
# tsunagu.svg＝ふつう　small.svg＝24 以下（すき間を省いて太く）　full.svg＝携帯が好きな形に切り抜く用（ふちまで塗る）
set -e; cd "$(dirname "$0")"; T=$(mktemp -d); trap 'rm -rf $T' EXIT; C=$(command -v google-chrome chromium | head -1)
png(){ echo "<body style='margin:0;background:transparent'><img src='file://$PWD/$1' style='display:block;width:$2px;height:$2px'>" > $T/$1$2.html; env -u DISPLAY -u WAYLAND_DISPLAY $C --headless --user-data-dir=$T/p$1$2 --no-first-run --hide-scrollbars --default-background-color=00000000 --window-size=600,600 --screenshot=$T/$1$2.png file://$T/$1$2.html 2>/dev/null; convert $T/$1$2.png -crop $2x$2+0+0 +repage -strip PNG32:$3; }
for s in 16 20 24 32 40 48 64 128 256; do [ $s -le 24 ] && f=small.svg || f=tsunagu.svg; png $f $s $T/i$s.png & done; png tsunagu.svg 192 ../crates/web/page/icon.png & png tsunagu.svg 512 ../crates/web/page/icon-512.png & png full.svg 512 ../crates/web/page/icon-full.png & wait
cp $T/i64.png ../crates/shell/tsh.png; python3 -I - $T ../crates/shell/tsh.ico <<'P'
import struct,sys
z=[16,20,24,32,40,48,64,128,256];d=[open(f'{sys.argv[1]}/i{s}.png','rb').read() for s in z];o=6+16*len(z);h=struct.pack('<3H',0,1,len(z))
for s,b in zip(z,d):h+=struct.pack('<4B2H2I',s%256,s%256,0,0,1,32,len(b),o);o+=len(b)
open(sys.argv[2],'wb').write(h+b''.join(d))
P
