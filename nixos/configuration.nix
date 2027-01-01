# Edit this configuration file to define what should be installed on
# your system. Help is available in the configuration.nix(5) man page, on
# https://search.nixos.org/options and in the NixOS manual (`nixos-help`).

{ config, lib, pkgs, ... }:

{
  imports =
    [ # Include the results of the hardware scan.
      ./hardware-configuration.nix
      ./clean-camera.nix
      ./obs.nix
    ] ++ lib.optional (builtins.pathExists ./local.nix) ./local.nix;   # this machine only, not in git

  # A build from the git repo cannot see local.nix and would remove Docker, the site and SSH.
  assertions = [{
    assertion = builtins.pathExists ./local.nix;
    message = "local.nix is missing, so this build would remove Docker, Shrimp Cat, cloudflared and SSH. Copy changed files into /etc/nixos and run: sudo nixos-rebuild switch --flake /etc/nixos#nixos";
  }];

  # GRUB and the Pen-Pen theme live in penpen-boot.nix.
  boot.loader.timeout = null;
  boot.kernelModules = [ "bfq" ];
  systemd.services.lactd.serviceConfig.IOSchedulingClass = "idle";
  systemd.services.NetworkManager-wait-online.enable = false;
  networking.modemmanager.enable = false;
  services.udev.packages = [ pkgs.libmtp.out ];
  services.udev.extraRules = ''
    ACTION=="add|change", KERNEL=="sd[a-z]", ATTR{queue/rotational}=="1", ATTR{queue/scheduler}="bfq"
  '';
  boot.consoleLogLevel = 3;

  # networking.hostName = "nixos"; # Define your hostname.

  # Configure network connections interactively with nmcli or nmtui.
  networking.networkmanager.enable = true;

  # Set your time zone.
  time.timeZone = "America/New_York";

  # Configure network proxy if necessary
  # networking.proxy.default = "http://user:password@proxy:port/";
  # networking.proxy.noProxy = "127.0.0.1,localhost,internal.domain";

  # Select internationalisation properties.
  # i18n.defaultLocale = "en_US.UTF-8";
  # console = {
  #   font = "Lat2-Terminus16";
  #   keyMap = "us";
  #   useXkbConfig = true; # use xkb.options in tty.
  # };

  # Alt+Space in the umbriel config runs kb-next: US, Japanese, German. The keys of fcitx5 stay off, they only work
  # inside a text box and Neovim needs Ctrl+Space. https://nixos.org/manual/nixos/stable/#module-services-input-methods-fcitx
  i18n.inputMethod = {
    enable = true;
    type = "fcitx5";
    fcitx5 = {
      waylandFrontend = true;
      ignoreUserConfig = true;
      addons = [ pkgs.fcitx5-mozc ];
      settings.globalOptions = {
        Hotkey = {
          TriggerKeys = "";
          AltTriggerKeys = "";
          EnumerateGroupForwardKeys = "";
          EnumerateGroupBackwardKeys = "";
          TogglePreedit = "";
        };
        Behavior.ShareInputState = "All";
        "Behavior/DisabledAddons"."0" = "clipboard";
      };
      settings.inputMethod = {
        GroupOrder."0" = "Default";
        "Groups/0" = {
          Name = "Default";
          "Default Layout" = "us";
          DefaultIM = "mozc";
        };
        "Groups/0/Items/0".Name = "keyboard-us";
        "Groups/0/Items/1".Name = "mozc";
        "Groups/0/Items/2".Name = "keyboard-de";
      };
      settings.addons.classicui.globalSection = {
        Font = "Noto Sans CJK JP 13";
        Theme = "default-dark";
      };
    };
  };

  # Enable the X11 windowing system.
  # services.xserver.enable = true;


  

  # Configure keymap in X11
  # services.xserver.xkb.layout = "us";
  # services.xserver.xkb.options = "eurosign:e,caps:escape";

  # Enable CUPS to print documents.
  # services.printing.enable = true;

  # Enable sound.
  # services.pulseaudio.enable = true;
  # OR
  # services.pipewire = {
  #   enable = true;
  #   pulse.enable = true;
  # };

  # Enable touchpad support (enabled default in most desktopManager).
  # services.libinput.enable = true;

  # Define a user account. Don't forget to set a password with ‘passwd’.
  # users.users.alice = {
  #   isNormalUser = true;
  #   extraGroups = [ "wheel" ]; # Enable ‘sudo’ for the user.
  #   packages = with pkgs; [
  #     tree
  #   ];
  # };

  # programs.firefox.enable = true;

  # List packages installed in system profile.
  # You can use https://search.nixos.org/ to find more packages (and options).
  # environment.systemPackages = with pkgs; [
  #   vim # Do not forget to add an editor to edit configuration.nix! The Nano editor is also installed by default.
  #   wget
  # ];

  # Some programs need SUID wrappers, can be configured further or are
  # started in user sessions.
  # programs.mtr.enable = true;
  # programs.gnupg.agent = {
  #   enable = true;
  #   enableSSHSupport = true;
  # };

  # List services that you want to enable:

  # Enable the OpenSSH daemon.
  # services.openssh.enable = true;

  # Open ports in the firewall.
  # networking.firewall.allowedTCPPorts = [ ... ];
  # networking.firewall.allowedUDPPorts = [ ... ];
  # Or disable the firewall altogether.
  # networking.firewall.enable = false;

  # Copy the NixOS configuration file and link it from the resulting system
  # (/run/current-system/configuration.nix). This is useful in case you
  # accidentally delete configuration.nix.
  # system.copySystemConfiguration = true;

  # This option defines the first version of NixOS you have installed on this particular machine,
  # and is used to maintain compatibility with application data (e.g. databases) created on older NixOS versions.
  #
  # Most users should NEVER change this value after the initial install, for any reason,
  # even if you've upgraded your system to a new NixOS release.
  #
  # This value does NOT affect the Nixpkgs version your packages and OS are pulled from,
  # so changing it will NOT upgrade your system - see https://nixos.org/manual/nixos/stable/#sec-upgrading for how
  # to actually do that.
  #
  # This value being lower than the current NixOS release does NOT mean your system is
  # out of date, out of support, or vulnerable.
  #
  # Do NOT change this value unless you have manually inspected all the changes it would make to your configuration,
  # and migrated your data accordingly.
  #
  # For more information, see `man configuration.nix` or https://nixos.org/manual/nixos/stable/options#opt-system.stateVersion .
  nix.settings.experimental-features = [ "nix-command" "flakes" ];
  # Keeps /nix small enough for the root partition.
  nix.settings.auto-optimise-store = true;
  boot.tmp.cleanOnBoot = true;
  nix.settings.min-free = 5368709120;
  nix.settings.max-free = 10737418240;
  nix.settings.max-jobs = 4;
  nix.settings.cores = 6;
  nix.daemonCPUSchedPolicy = "idle";
  nix.daemonIOSchedClass = "idle";
  zramSwap = {
    enable = true;
    memoryPercent = 50;
  };
  nix.gc = {
    automatic = true;
    dates = "weekly";
    options = "";
  };
  systemd.services.nix-gc.preStart = ''
    ${config.nix.package}/bin/nix-env -p /nix/var/nix/profiles/system --delete-generations +2
  '';
  system.stateVersion = "26.05"; # Did you read the comment?

  users.groups.chrome.gid = 1000;

  users.users.chrome = {
    isNormalUser = true;
    uid = 1000;
    group = "chrome";
    extraGroups = [ "wheel" "networkmanager" "video" "render" ];
    createHome = false;
    shell = pkgs.zsh;
  };
  nixpkgs.config.allowUnfree = true;

  hardware.graphics.enable = true;

  services.xserver.videoDrivers = [ "nvidia" ];

  hardware.nvidia.open = true;
  hardware.nvidia.modesetting.enable = true;

  systemd.services.greetd.serviceConfig.Type = lib.mkForce "simple";

  fileSystems = lib.genAttrs [ "/home/chrome/.cache" "/home/chrome/.config" "/home/chrome/.local/state" "/home/chrome/.local/share/fonts" "/home/chrome/.local/share/icons" "/home/chrome/.local/share/applications" "/home/chrome/.local/share/qalculate" "/home/chrome/Applications" "/home/chrome/Calibre Library" "/home/chrome/Codebases" "/home/chrome/Desktop" "/home/chrome/Documents" "/home/chrome/Downloads" "/home/chrome/Music" "/home/chrome/Pictures" "/home/chrome/Projects" "/home/chrome/Videos" "/home/chrome/nix-brain" "/home/chrome/second-brain" ] (p: {
    device = "/ssd" + lib.removePrefix "/home" p;
    fsType = "none";
    options = [ "bind" ];
  }) // {
    "/home/chrome/Storage" = {
      device = "/dev/disk/by-label/storage";
      fsType = "ext4";
      options = [ "noatime" "nofail" ];
    };
  };

  services.displayManager.noctalia-greeter = {
    enable = true;
    passwordless-sync-users = [ "chrome" ];
    settings.appearance.hide_logo = true;
    settings.output = {
      name = "DP-1";
      width = 3440;
      height = 1440;
      refresh_rate = 240;
    };
    settings.cursor = {
      theme = "Bibata-Modern-Ice";
      size = 24;
      path = pkgs.bibata-cursors;
    };
  };

  security.sudo.extraConfig = "Defaults insults";
  services.cloudflare-warp.enable = true;
  security.rtkit.enable = true;

  services.pipewire = {
    enable = true;
    alsa.enable = true;
    alsa.support32Bit = true;
    pulse.enable = true;
    extraLv2Packages = [ pkgs.lsp-plugins ];
  };
  systemd.user.services.filter-chain.wantedBy = [ "default.target" ];
  # A switch must never restart the audio stack: open apps lose their sound until reopened.
  # Changes to these apply at the next login instead.
  systemd.user.services.pipewire.restartIfChanged = false;
  systemd.user.services.pipewire-pulse.restartIfChanged = false;
  systemd.user.services.wireplumber.restartIfChanged = false;
  systemd.user.services.filter-chain.restartIfChanged = false;

  # Stock Tela folders are drawn with currentColor, so Luciole paints them with the Noctalia palette.
  programs.dconf.profiles.user.databases = [
    { settings."org/gnome/desktop/interface".icon-theme = "Tela-circle-dark"; }
  ];

  environment.systemPackages = with pkgs; [
    (callPackage ./mousiki.nix { })
    (callPackage ./file-tui.nix { })
    (callPackage ./tools.nix { })
    qimgv
    gitleaks
    tela-circle-icon-theme
    linux-wallpaperengine
    (callPackage ./vesktop.nix { })
    (callPackage ./obsidian.nix { })
    koreader
    calibre
    qbittorrent
    ffmpegthumbnailer
    filezilla
    footage
    gimp
    blender
    libreoffice
    mpv
    spotify
    tmux
    btop
    gh
    glab
    fzf
    neovim
    git
    fastfetch
    wl-clipboard
    pavucontrol
    wofi
    grim
    slurp
    satty
    chromium
    _7zz
    drm_info
    ffuf
    thc-hydra
    inter
    jdk21
    localsend
    mgba
    nvtopPackages.nvidia
    exiftool
    python3Packages.pip
    pipx
    python3Packages.wfuzz
    adw-gtk3
    ghidra
    uv
    fd
    ffmpeg
    gcc
    gnumake
    (webcamoid.overrideAttrs (o: {
      patches = (o.patches or [ ]) ++ [ ./webcamoid-look.patch ./webcamoid-video-reader.patch ];
      # Its GStreamer reader finds no codecs here: no picture for the last video, and a crash at start.
      cmakeFlags = (o.cmakeFlags or [ ]) ++ [ "-DNOGSTREAMER=ON" ];
      # Qt keeps a compiled copy of the window and would show the old one after a patch change.
      qtWrapperArgs = [ "--set" "QML_DISABLE_DISK_CACHE" "1" ];
    }))
    imagemagick
    lazygit
    libnotify
    mpvpaper
    nodejs
    python3
    ripgrep
    socat
    steamcmd
    tesseract
    tree-sitter
    unzip
    w3m
    wf-recorder
    xclip
    yt-dlp
    zenity
    (symlinkJoin {
      name = "quickshell";
      paths = [ quickshell ];
      nativeBuildInputs = [ makeWrapper ];
      postBuild = ''
        for f in $out/bin/*; do
          wrapProgram "$f" --prefix QML_IMPORT_PATH : ${qt6.qt5compat}/lib/qt-6/qml
        done
      '';
    })
  ];
  environment.etc."anime4k".source = pkgs.anime4k;
  virtualisation.podman.enable = true;

  programs.starship.enable = true;
  programs.nix-ld.enable = true;
  programs.appimage = {
    enable = true;
    binfmt = true;
  };
  services.upower.enable = true;
  services.power-profiles-daemon.enable = true;
  systemd.services.power-profiles-daemon.wantedBy = [ "multi-user.target" ];
  services.gnome.gnome-keyring.enable = true;

  programs.steam.enable = true;
  services.lact.enable = true;
  services.gvfs.enable = true;

    qt = {
      enable = true;
      platformTheme = "qt5ct";
    };

    fonts.packages = [ pkgs.nerd-fonts.jetbrains-mono ];

    programs.zsh = {
      enable = true;
      enableCompletion = true;
      autosuggestions.enable = true;
      syntaxHighlighting.enable = true;
      ohMyZsh = {
        enable = true;
        plugins = [ "git" "fzf" "tmux" ];
      };
  };	
}
