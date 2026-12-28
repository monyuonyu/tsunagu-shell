#!/bin/bash
# 配布する Linux 版。古めの Linux（glibc 2.28）の中で組み立てると、それより新しい Linux で動く。出る所: target/linux/release/tsh
set -euo pipefail; cd "$(dirname "$0")/.."; R=$(rustup show home); T=$(rustc --print sysroot); mkdir -p target/linux
docker run --rm -v "$PWD:/w" -v "$R:$R:ro" -w /w -e HOME=/tmp -e OWNER="$(id -u):$(id -g)" -e CARGO_HOME=/tmp/cargo -e PATH="$T/bin:/usr/bin:/bin" almalinux@sha256:768bedc30fe0a536adb0a65d2eddb7caad364e514fbddd0ae9e026975f590342 \
  bash -c 'dnf -qy install gcc >/dev/null && cargo build --release --locked --target-dir target/linux -p tsunagu-shell && chown -R "$OWNER" target/linux'
v=$(objdump -T target/linux/release/tsh | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1); echo "要る glibc: $v"; [ "$(printf '%s\n' GLIBC_2.28 "$v" | sort -V | tail -1)" = GLIBC_2.28 ]
