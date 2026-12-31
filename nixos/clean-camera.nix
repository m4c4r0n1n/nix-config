{ config, lib, pkgs, ... }:

let
  loopback = "${config.boot.kernelPackages.v4l2loopback.bin}/bin/v4l2loopback-ctl";
  # Needs AVX2 to keep up with 30 frames a second.
  steady = pkgs.runCommandCC "steady" { nativeBuildInputs = [ pkgs.rustc ]; } ''
    mkdir -p $out/lib/frei0r-1
    rustc --edition 2024 -O -C target-cpu=x86-64-v3 --crate-type cdylib -o $out/lib/frei0r-1/steady.so ${./steady.rs}
  '';
  chain = lib.concatStringsSep " ! ";
  input = chain [
    "v4l2src device=/dev/webcam"
    "image/jpeg,width=1920,height=1080,framerate=30/1"
    "jpegdec"
    "queue max-size-buffers=2"
    "videoconvert n-threads=4"
    "queue max-size-buffers=2"
    "frei0r-filter-steady"
    "queue max-size-buffers=2"
    "videoconvert n-threads=4"
  ];
  output = chain [
    "appsrc name=appsrc caps=video/x-raw,format=YUY2,colorimetry=bt601,width=1920,height=1080,framerate=30/1"
    "videoconvert"
    "v4l2sink name=v4l2sink device=/dev/video10 sync=false"
  ];
in
{
  services.udev.extraRules = ''
    SUBSYSTEM=="video4linux", ATTRS{idVendor}=="048e", ATTRS{idProduct}=="0880", ATTR{index}=="0", SYMLINK+="webcam", TAG+="systemd", ENV{SYSTEMD_WANTS}+="v4l2-relayd-cleancam.service"
  '';

  services.v4l2-relayd.instances.cleancam = {
    enable = true;
    cardLabel = "Clean Camera";
    input.pipeline = input;
  };

  # Runs only while the webcam is plugged in, so a replug always starts it fresh.
  systemd.services.v4l2-relayd-cleancam = {
    wantedBy = lib.mkForce [ ];
    bindsTo = [ "dev-webcam.device" ];
    after = [ "dev-webcam.device" ];
    environment.FREI0R_PATH = "${steady}/lib/frei0r-1";
    environment.STEADY_CAMERA = "/dev/webcam";
    # A fixed number, or it can take video0 at boot and apps open the wrong one.
    # An app that still has it open keeps the old one alive, so that one is used again.
    preStart = lib.mkForce ''
      mkdir -p $(dirname $V4L2_DEVICE_FILE)
      [ -e /dev/video10 ] || ${loopback} add -x 1 -b 4 -n "Clean Camera" /dev/video10
      echo /dev/video10 > $V4L2_DEVICE_FILE
    '';
    # The module's own script drops every frame that took time to clean, sync=false keeps them.
    script = lib.mkForce ''
      exec ${pkgs.v4l2-relayd}/bin/v4l2-relayd -i "${input}" -o "${output}"
    '';
  };

  # OBS needs a camera of its own to send to, Clean Camera is always taken.
  systemd.services.obs-camera = {
    description = "Virtual camera for OBS";
    wantedBy = [ "multi-user.target" ];
    after = [ "systemd-modules-load.service" ];
    serviceConfig = {
      Type = "oneshot";
      RemainAfterExit = true;
      ExecStart = ''${loopback} add -x 1 -n "OBS Virtual Camera" /dev/video11'';
      ExecStop = "${loopback} delete /dev/video11";
    };
  };
}
