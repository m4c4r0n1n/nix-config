{ appimageTools, fetchurl, makeWrapper }:

let
  pname = "obsidian";
  version = "1.15.1";
  src = fetchurl {
    url = "https://github.com/obsidianmd/obsidian-releases/releases/download/v${version}/Obsidian-${version}.AppImage";
    hash = "sha256-UV/0m7Jj0IhBBprcRgAtrpRWLlBB+3dis6Hct74QpRo=";
  };
  contents = appimageTools.extractType2 { inherit pname version src; };
in
appimageTools.wrapType2 {
  inherit pname version src;

  nativeBuildInputs = [ makeWrapper ];

  extraInstallCommands = ''
    wrapProgram $out/bin/obsidian \
      --add-flags "--ozone-platform-hint=auto --enable-wayland-ime=true"
    install -Dm644 ${contents}/md.obsidian.Obsidian.desktop $out/share/applications/md.obsidian.Obsidian.desktop
    substituteInPlace $out/share/applications/md.obsidian.Obsidian.desktop --replace-fail "Exec=AppRun --no-sandbox" "Exec=obsidian"
    install -Dm644 ${contents}/obsidian.png $out/share/icons/hicolor/512x512/apps/obsidian.png
  '';
}
