{
  lib,
  rustPlatform,
}:
rustPlatform.buildRustPackage {
  pname = "aw-watcher-herdr";
  version = "0.1.0";

  src = lib.cleanSourceWith {
    src = ./.;
    filter =
      path: type:
      lib.cleanSourceFilter path type
      && !(builtins.elem (builtins.baseNameOf path) [
        "target"
        "devenv.nix"
        "devenv.yaml"
        "devenv.lock"
        ".devenv"
        ".direnv"
        ".envrc"
        ".github"
        "flake.nix"
        "flake.lock"
      ]);
  };

  cargoLock = {
    lockFile = ./Cargo.lock;
    outputHashes = {
      "aw-client-rust-0.1.0" = "sha256-VnzPgqNnk/5w7ey9A9ebJAzQcp+HQS6NFCjac6yyLrk=";
    };
  };

  postInstall = ''
    install -Dm644 visualization/index.html \
      "$out/share/aw-watcher-herdr/visualization/index.html"
  '';

  meta = {
    description = "ActivityWatch watcher for Herdr desktop app focus and multi-agent concurrency state";
    homepage = "https://github.com/Lysanleo/aw-watcher-herdr";
    license = lib.licenses.mit;
    mainProgram = "aw-watcher-herdr";
    platforms = lib.platforms.unix;
  };
}
