#!/bin/bash
# 本物の画面のかわりに試し絵を出す版（試験用）。ふつうの版と混ざらないよう、別の場所（target/demo）に組み立てる
cd "$(dirname "$0")/.." || exit 1
PATH=$HOME/.cargo/bin:$PATH CARGO_TARGET_DIR=target/demo \
  cargo build -q --release -p tsunagu-shell -p tsunagu-host --features demo
