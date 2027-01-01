{ pkgs, ... }:

let
  fit = pkgs.runCommandCC "obs-fit" {
    nativeBuildInputs = [ pkgs.rustc ];
    # Without this OBS cannot find the graphics card's own video encoder.
    passthru.obsWrapperArguments = [ "--prefix LD_LIBRARY_PATH : /run/opengl-driver/lib" ];
  } ''
    mkdir -p $out/lib/obs-plugins
    rustc --edition 2024 -O --crate-type cdylib -L ${pkgs.obs-studio}/lib -o $out/lib/obs-plugins/obs-fit.so ${./obs-fit.rs}
  '';
in
{
  programs.obs-studio = {
    enable = true;
    plugins = [ fit ];
  };
}
