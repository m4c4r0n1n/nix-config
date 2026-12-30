# Mousiki Plus, built from its release source.
{ lib, stdenv, fetchFromGitHub, cmake, pkg-config, makeWrapper, alsa-lib
, libpulseaudio, SDL2, ffmpeg, yt-dlp, python3, curl, wl-clipboard, dbus }:

stdenv.mkDerivation rec {
  pname = "mousiki-plus";
  version = "5.6.0";

  src = fetchFromGitHub {
    owner = "StSchwerdtfeger";
    repo = "mousiki-plus";
    rev = "v${version}";
    hash = "sha256-PRRebNS7F67uH/Moan3MM36nr7optTyFFKEW1ND0VAQ=";
  };

  # Gradients use the wallpaper palette, and YouTube streams keep their thumbnail.
  patches = [ ./mousiki-palette.patch ./mousiki-thumbnails.patch ./mousiki-video-search.patch ];

  # 50 YouTube results instead of 15, through yt-dlp: the quick script stops at 19.
  postPatch = ''
    substituteInPlace src/app_playback.cpp --replace-fail \
      'online_.search(query, /*count=*/15, path_utf8(fast_search_script_))' \
      'online_.search(query, /*count=*/50)'
  '';

  # The source misses this include, which newer GCC rejects.
  env.CXXFLAGS = "-include cstdint";

  nativeBuildInputs = [ cmake pkg-config makeWrapper ];
  buildInputs = [ alsa-lib libpulseaudio SDL2 ];

  # It looks for scripts/ and its data files beside the real binary.
  installPhase = ''
    runHook preInstall
    mkdir -p $out/lib/mousiki $out/bin
    cp mousiki $out/lib/mousiki/
    cp -r scripts $out/lib/mousiki/
    cp $src/stations.txt $src/radio_config.txt $out/lib/mousiki/
    makeWrapper $out/lib/mousiki/mousiki $out/bin/mousiki \
      --prefix PATH : ${lib.makeBinPath [ ffmpeg yt-dlp python3 curl wl-clipboard ]} \
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath [ alsa-lib libpulseaudio SDL2 dbus ]}
    runHook postInstall
  '';
}
