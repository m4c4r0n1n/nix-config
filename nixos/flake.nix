
{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

  inputs.noctalia-greeter = {
    url = "github:noctalia-dev/noctalia-greeter";
    inputs.nixpkgs.follows = "nixpkgs";
  };

  inputs.evangelion = {
    url = "github:Aleph1-9012/Evangelion";
    flake = false;
  };

  inputs.nixpkgs-unstable.url = "github:NixOS/nixpkgs/nixos-unstable";
  
  inputs.umbriel.url = "github:noctalia-dev/umbriel/cachix";

  inputs.noctalia.url = "github:noctalia-dev/noctalia/cachix";

  inputs.luciole.url = "github:noctalia-dev/luciole/cachix";

  inputs.zen-browser.url = "github:0xc000022070/zen-browser-flake";

  inputs.dev-filter = {
    url = "github:quenhus/uBlock-Origin-dev-filter";
    flake = false;
  };

  outputs = { self, nixpkgs, nixpkgs-unstable, umbriel, zen-browser, noctalia, evangelion, noctalia-greeter, dev-filter, luciole, ... }: {
    nixosConfigurations.nixos = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        ./configuration.nix
        (import ./penpen-boot.nix evangelion)
        (import ./searxng.nix { inherit zen-browser nixpkgs-unstable dev-filter; })
        noctalia-greeter.nixosModules.default
	umbriel.nixosModules.default
	noctalia.nixosModules.default
	luciole.nixosModules.default
	({ ... }: {
	 programs.umbriel.enable = true;
	 programs.umbriel.package = umbriel.packages."x86_64-linux".default.overrideAttrs (o: { patches = (o.patches or [ ]) ++ [ ./umbriel-hdr-capture.patch ./umbriel-window-cursor.patch ]; });
	 programs.luciole.enable = true;
	 xdg.portal.extraPortals = [ luciole.packages."x86_64-linux".default ];
         programs.noctalia.enable = true;
  programs.noctalia.package = import ./noctalia-bars.nix noctalia.packages."x86_64-linux".default;
  services.displayManager.noctalia-greeter.package = noctalia-greeter.packages."x86_64-linux".default.overrideAttrs (o: { patches = (o.patches or [ ]) ++ [ ./noctalia-greeter-10bit.patch ]; });
	 
	 nixpkgs.overlays = [ (_: _: {
	   linux-wallpaperengine = nixpkgs-unstable.legacyPackages."x86_64-linux".linux-wallpaperengine.overrideAttrs (o: {
	     patches = (o.patches or [ ]) ++ [ ./wallpaperengine-level.patch ./wallpaperengine-scenes.patch ];
	     buildInputs = (o.buildInputs or [ ]) ++ [ nixpkgs-unstable.legacyPackages."x86_64-linux".fontconfig ];
	   });
	 }) ];
	 environment.systemPackages = [
	   (nixpkgs-unstable.legacyPackages."x86_64-linux".netwatch.overrideAttrs (o: { checkFlags = (o.checkFlags or [ ]) ++ [ "--skip=sandbox::linux::tests::parser_layer_leaves_fast_open_and_autobind_open" ]; }))
	   (nixpkgs-unstable.legacyPackages."x86_64-linux".ghostty.overrideAttrs (o: { patches = (o.patches or [ ]) ++ [ ./ghostty-drag-out.patch ]; }))
	   (nixpkgs-unstable.legacyPackages."x86_64-linux".picard.overrideAttrs (o: { version = "3.0.6"; patches = [ ]; src = o.src.override { tag = "release-3.0.6"; hash = "sha256-vm4YUEF9CekhbHImKx9sYvVSQsEm0Iuq+MyV2uRdUJE="; }; }))
	 ];
	 nix.settings.extra-substituters = [
	   "https://umbriel.cachix.org"
	 ];

	 nix.settings.extra-trusted-public-keys = [
	   "umbriel.cachix.org-1:JfNq/2yg2S6D6z4Z2dVSZrZlDPQTKtexB6GAVLD98nw="
	 ];
       })
     ];
   };
 };
}
