{ appimageTools, fetchurl, makeWrapper }:

let
  pname = "vesktop";
  version = "1.7.3";
  src = fetchurl {
    url = "https://github.com/Vencord/Vesktop/releases/download/v${version}/Vesktop-${version}.AppImage";
    hash = "sha256-J0sNm9GkQIrsVXnwuld8TvoUYQyrCGlDsmYMyTfX7+M=";
  };
  contents = appimageTools.extractType2 { inherit pname version src; };
in
appimageTools.wrapType2 {
  inherit pname version src;

  nativeBuildInputs = [ makeWrapper ];

  extraInstallCommands = ''
    wrapProgram $out/bin/vesktop \
      --add-flags "--ozone-platform-hint=auto --enable-features=WaylandWindowDecorations --enable-wayland-ime=true"
    install -Dm644 ${contents}/vesktop.desktop $out/share/applications/vesktop.desktop
    substituteInPlace $out/share/applications/vesktop.desktop --replace-fail "Exec=AppRun" "Exec=vesktop"
    install -Dm644 ${contents}/vesktop.svg $out/share/icons/hicolor/scalable/apps/vesktop.svg
  '';
}
