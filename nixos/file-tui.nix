{ lib, rustPlatform, fetchFromGitHub, makeWrapper, librsvg, ffmpeg, poppler-utils, fd, ripgrep, wl-clipboard, xdg-utils, libarchive, zip, glib, ripdrag }:

rustPlatform.buildRustPackage {
  pname = "file-tui";
  version = "1.0.0";

  src = fetchFromGitHub {
    owner = "m4c4r0n1n";
    repo = "file-tui";
    rev = "a9b1144839e205cf91afae8b0146a9d88a9cc642";
    hash = "sha256-RhrSU0nW0vIVeyl5oWSN/KS7L1TPU7IM0fn3wra94/s=";
  };

  cargoHash = "sha256-/pFY+Cic3GV83Iavmocsr8l5eoBEYcyDinwSAAqZwTo=";
  nativeBuildInputs = [ makeWrapper ];
  doCheck = false;

  postInstall = ''
    wrapProgram $out/bin/file-tui --set-default TERMINAL ghostty --prefix PATH : ${lib.makeBinPath [ librsvg ffmpeg poppler-utils fd ripgrep wl-clipboard xdg-utils libarchive zip glib ripdrag ]}
    install -Dm644 file-tui.desktop $out/share/applications/file-tui.desktop
  '';
}
