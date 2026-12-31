{ lib, rustPlatform, fetchFromGitHub, makeWrapper, librsvg, ffmpeg, poppler-utils, fd, ripgrep, wl-clipboard, xdg-utils, libarchive, zip, glib, ripdrag }:

rustPlatform.buildRustPackage {
  pname = "file-tui";
  version = "1.1.0";

  src = fetchFromGitHub {
    owner = "m4c4r0n1n";
    repo = "file-tui";
    rev = "cd4776b704c431198ed6c0abb7b08a4ffb6d426c";
    hash = "sha256-KxUk7nDyCnwMm+r4FSyBCTxPySPY9B6+KQEJTasJN84=";
  };

  cargoHash = "sha256-poTn4HBpZkx8IkWezre6AmytubdmQ+hwFgXKo9AyaX0=";
  nativeBuildInputs = [ makeWrapper ];
  buildInputs = [ libarchive ];
  doCheck = false;

  postInstall = ''
    wrapProgram $out/bin/file-tui --set-default TERMINAL ghostty --prefix PATH : ${lib.makeBinPath [ librsvg ffmpeg poppler-utils fd ripgrep wl-clipboard xdg-utils libarchive zip glib ripdrag ]}
    install -Dm644 file-tui.desktop $out/share/applications/file-tui.desktop
  '';
}
