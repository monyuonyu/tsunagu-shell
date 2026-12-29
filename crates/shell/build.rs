//! Windows 版に、作者・版・説明（右クリック → プロパティ → 詳細）と、見た目と「ダブルクリックでは黒い窓を出さない」の指定（tsh.manifest）を付ける。権限は起こした人のまま（asInvoker）
fn main() {
    println!("cargo:rerun-if-changed=tsh.manifest");
    println!("cargo:rerun-if-changed=tsh.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    let o = std::env::var("OUT_DIR").unwrap();
    std::fs::write(
        format!("{o}/tsh.rc"),
        format!(
            "1 24 \"{0}/tsh.manifest\"\n1 ICON \"{0}/tsh.ico\"\n{1}",
            std::env::var("CARGO_MANIFEST_DIR").unwrap(),
            about()
        ),
    )
    .unwrap();
    assert!(["x86_64-w64-mingw32-windres", "windres"]
        .iter()
        .find_map(|w| std::process::Command::new(w)
            .args([
                &format!("{o}/tsh.rc"),
                "-c",
                "65001",
                "-O",
                "coff",
                "-o",
                &format!("{o}/tsh.o")
            ])
            .status()
            .ok())
        .expect("windres（MinGW の binutils）が要る")
        .success());
    println!("cargo:rustc-link-arg-bins={o}/tsh.o");
}

/// 作者・版・説明。版は Cargo.toml の1か所だけ
fn about() -> String {
    let v = std::env::var("CARGO_PKG_VERSION").unwrap();
    let n = v.replace('.', ",");
    let mut s = format!("1 VERSIONINFO\nFILEVERSION {n},0\nPRODUCTVERSION {n},0\nFILEOS 0x40004\nFILETYPE 1\nBEGIN\nBLOCK \"StringFileInfo\"\nBEGIN\nBLOCK \"041104B0\"\nBEGIN\n");
    for (k, t) in [("CompanyName", "monyuonyu"), ("FileDescription", "つなぐ"), ("FileVersion", &v), ("InternalName", "tsh"), ("LegalCopyright", "Copyright (c) 2026 monyuonyu. BSD 3-Clause License"), ("OriginalFilename", "tsh.exe"), ("ProductName", "tsunagu-shell"), ("ProductVersion", &v), ("Comments", "tsh = tsunagu shell。自分の機械どうしの遠隔操作（命令・ファイル・画面） https://github.com/monyuonyu/tsunagu-shell")] { s += &format!("VALUE \"{k}\", \"{t}\\0\"\n"); }
    s + "END\nEND\nBLOCK \"VarFileInfo\"\nBEGIN\nVALUE \"Translation\", 0x411, 1200\nEND\nEND\n"
}
