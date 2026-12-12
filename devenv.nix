{ pkgs, ... }:
{
  packages = with pkgs; [
    rustc
    cargo
    clippy
    rustfmt
    rust-analyzer
  ];

  env.RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";

  enterTest = ''
    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test --locked
  '';
}
