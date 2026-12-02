{ zen-browser, nixpkgs-unstable }:
{ pkgs, lib, ... }:
let
  url = "http://127.0.0.1:8888";
  hashcat = nixpkgs-unstable.legacyPackages."x86_64-linux".hashcat;
  css = "http://127.0.0.1:1928/searxng.css";
  on = names: map (name: { inherit name; disabled = false; }) names;
  off = names: map (name: { inherit name; disabled = true; }) names;
  icon = name: body: "'${name}' : '<svg viewBox=\"0 0 512 512\" class=\"ionicon __jinja_class_placeholder__\" aria-hidden=\"true\">${body}</svg>',\n    ";
  stroke = "fill=\"none\" stroke=\"currentColor\" stroke-linecap=\"round\" stroke-linejoin=\"round\" stroke-width=\"32px\"";
  icons = icon "cart" "<circle cx=\"176\" cy=\"416\" r=\"16\" ${stroke}/><circle cx=\"400\" cy=\"416\" r=\"16\" ${stroke}/><path d=\"M48 80h64l48 272h256M160 288h249.44a8 8 0 0 0 7.85-6.43l28.8-144a8 8 0 0 0-7.85-9.57H128\" ${stroke}/>"
    + icon "shield" "<path d=\"M256 48L96 112v128c0 112 72 192 160 224 88-32 160-112 160-224V112z\" ${stroke}/><path d=\"M192 256l48 48 80-96\" ${stroke}/>"
    + "'appstore' :";
  sitesearchIn = categories: name: shortcut: base: disabled: sites: {
    inherit name shortcut disabled sites categories;
    engine = "site_search";
    base_engine = base;
    base_settings = if base == "yandex" then { search_type = "web"; } else { };
    timeout = 6.0;
  };
  sitesearch = sitesearchIn [ "security" ];
  shopsearch = sitesearchIn [ "shopping" ];
  stores = [
    "amazon.com"
    "ebay.com"
    "bestbuy.com"
    "target.com"
    "newegg.com"
    "costco.com"
    "bhphotovideo.com"
    "homedepot.com"
    "lowes.com"
    "etsy.com"
  ];
  studySites = [
    "book.hacktricks.wiki"
    "gtfobins.github.io"
    "gtfobins.org"
    "lolbas-project.github.io"
    "swisskyrepo.github.io"
    "portswigger.net"
    "cheatsheetseries.owasp.org"
    "owasp.org"
    "attack.mitre.org"
    "exploit-db.com"
    "0xdf.gitlab.io"
    "hashcat.net"
    "infosecwriteups.com"
  ];
  autoconfig = pkgs.writeText "searxng.js" ''
    pref("general.config.filename", "searxng.cfg");
    pref("general.config.obscure_value", 0);
    pref("general.config.sandbox_enabled", false);
  '';
  mozillaCfg = pkgs.writeText "searxng.cfg" ''
    //
    const { AboutNewTab } = ChromeUtils.importESModule("resource:///modules/AboutNewTab.sys.mjs");
    const home = "${url}/";
    AboutNewTab.newTabURL = home;
    defaultPref("browser.startup.homepage", home);

    const ready = browser =>
      browser.currentURI.spec === home && !browser.webProgress?.isLoadingDocument;

    const popBar = win => {
      win.gURLBar.search("");
      win.document.getElementById("Browser:OpenLocation").doCommand();
    };

    const whenHome = (win, browser, skip, tries = 0) => {
      if (win.closed || tries > 60 || win.gURLBar.hasAttribute("breakout-extend")) {
        return;
      }
      if (browser && win.gBrowser.selectedBrowser !== browser) {
        return;
      }
      const current = browser || win.gBrowser.selectedBrowser;
      if (ready(current) && !skip(win)) {
        popBar(win);
        return;
      }
      win.setTimeout(() => whenHome(win, browser, skip, tries + 1), 100);
    };

    Services.obs.addObserver(subject => {
      subject.wrappedJSObject?.then(browser => whenHome(browser.ownerDocument.defaultView, browser, () => false));
    }, "browser-open-newtab-start");

    Services.obs.addObserver(win => {
      whenHome(win, null, w => w.gURLBar.focused);
    }, "browser-delayed-startup-finished");
  '';
  zenUnwrapped = (zen-browser.packages."x86_64-linux".twilight-unwrapped.override {
    extraPolicies.SearchEngines = {
      Add = [
        {
          Name = "SearXNG";
          Description = "local search";
          Alias = "@sx";
          Method = "GET";
          URLTemplate = "${url}/search?q={searchTerms}";
          SuggestURLTemplate = "${url}/autocompleter?q={searchTerms}";
          IconURL = "${url}/static/themes/simple/img/favicon.png";
        }
      ];
      Default = "SearXNG";
      DefaultPrivate = "SearXNG";
    };
  }).overrideAttrs (o: {
    postInstall = (o.postInstall or "") + ''
      dir=$(echo "$out"/lib/zen-bin-*)
      chmod u+w "$dir" "$dir/defaults/pref"
      install -Dm644 ${autoconfig} "$dir/defaults/pref/searxng.js"
      install -Dm644 ${mozillaCfg} "$dir/searxng.cfg"
    '';
  });
  zen = import "${zen-browser}/wrap-zen.nix" zen-browser.inputs.nixpkgs.legacyPackages."x86_64-linux".wrapFirefox zenUnwrapped { };
in
{
  services.searx = {
    enable = true;
    package = nixpkgs-unstable.legacyPackages."x86_64-linux".searxng.overrideAttrs (o: {
      postPatch = (o.postPatch or "") + ''
        substituteInPlace searx/templates/simple/base.html \
          --replace-fail "</head>" "<link rel=\"stylesheet\" href=\"${css}\" type=\"text/css\"></head>"
        substituteInPlace searx/templates/simple/icons.html \
          --replace-fail "'appstore' :" ${lib.escapeShellArg icons}
        substituteInPlace searx/templates/simple/categories.html \
          --replace-fail '"science": "school",' ${lib.escapeShellArg "\"science\": \"school\",\n    \"shopping\": \"cart\",\n    \"security\": \"shield\","}
        substituteInPlace searx/settings.yml \
          --replace-fail ${lib.escapeShellArg "  news:\n  map:"} ${lib.escapeShellArg "  news:\n  shopping:\n  map:"}
        substituteInPlace searx/settings.yml \
          --replace-fail ${lib.escapeShellArg "  it:\n  science:"} ${lib.escapeShellArg "  it:\n  security:\n  science:"}
        substituteInPlace searx/engines/duckduckgo.py \
          --replace-fail ${lib.escapeShellArg "    t_range: str = time_range_dict"} ${lib.escapeShellArg "    if params[\"safesearch\"] == 0:\n        data[\"kp\"] = \"-2\"\n        params[\"cookies\"][\"kp\"] = \"-2\"\n\n    t_range: str = time_range_dict"}
        substituteInPlace searx/engines/duckduckgo_web.py \
          --replace-fail '&t=h_&ia=web"' '&t=h_&ia=web&kp=-2"'
        for f in bing_images bing_videos bing_news; do
          substituteInPlace searx/engines/$f.py \
            --replace-fail '        "q": query,' ${lib.escapeShellArg "        \"q\": query,\n        \"adlt\": {0: \"off\", 1: \"moderate\", 2: \"strict\"}.get(params.get(\"safesearch\", 0), \"off\"),"}
        done
        cp ${./searxng-bing-shopping.py} searx/engines/bing_shopping.py
        cp ${./searxng-site-search.py} searx/engines/site_search.py
        cp ${./searxng-crtsh.py} searx/engines/crtsh.py
        cp ${./searxng-wayback.py} searx/engines/wayback.py
        cp ${./searxng-walmart.py} searx/engines/walmart.py
        cp ${./searxng-hashid.py} searx/plugins/hashid.py
        HOME=$TMPDIR XDG_DATA_HOME=$TMPDIR XDG_CACHE_HOME=$TMPDIR XDG_CONFIG_HOME=$TMPDIR \
          ${hashcat}/bin/hashcat --hash-info --machine-readable | sed -n '/^{/,$p' \
          | ${pkgs.jq}/bin/jq -c 'with_entries(select(.value.is_deprecated | not)) | map_values({name, example_hash: .example_hash[0:200], length: (.example_hash | length)})' \
          > searx/data/hashcat.json
        substituteInPlace searx/templates/simple/results.html \
          --replace-fail '<div id="urls" role="main">' ${lib.escapeShellArg ("<div id=\"urls\" role=\"main\">\n" + builtins.readFile ./searxng-artex.html + builtins.readFile ./searxng-tools.html)}
      '';
    });
    environmentFile = "/var/lib/searx-secret/env";
    faviconsSettings.favicons.cfg_schema = 1;
    settings = {
      use_default_settings = true;
      server = {
        bind_address = "127.0.0.1";
        port = 8888;
        secret_key = "$SEARX_SECRET_KEY";
        limiter = false;
        public_instance = false;
        image_proxy = true;
        method = "GET";
      };
      search = {
        safe_search = 0;
        autocomplete = "duckduckgo";
        favicon_resolver = "duckduckgo";
        default_lang = "en-US";
      };
      ui = {
        query_in_title = false;
        center_alignment = true;
      };
      plugins."searx.plugins.oa_doi_rewrite.SXNGPlugin".active = true;
      plugins."searx.plugins.hashid.SXNGPlugin".active = true;
      hostnames = {
        low_priority = [
          "(.*\\.)?quora\\.com$"
          "(.*\\.)?answers\\.com$"
          "(.*\\.)?ehow\\.com$"
          "(.*\\.)?softonic\\.[a-z.]+$"
          "(.*\\.)?brainly\\.[a-z.]+$"
          "(.*\\.)?chegg\\.com$"
          "(.*\\.)?coursehero\\.com$"
        ];
        remove = [ "(.*\\.)?pinterest\\.[a-z.]+$" ];
        high_priority = [
          "(.*\\.)?wikipedia\\.org$"
          "wiki\\.archlinux\\.org$"
          "wiki\\.nixos\\.org$"
          "search\\.nixos\\.org$"
          "(.*\\.)?github\\.com$"
          "(.*\\.)?stackoverflow\\.com$"
          "(.*\\.)?stackexchange\\.com$"
          "developer\\.mozilla\\.org$"
          "book\\.hacktricks\\.wiki$"
          "gtfobins\\.github\\.io$"
          "gtfobins\\.org$"
          "portswigger\\.net$"
          "(.*\\.)?owasp\\.org$"
          "attack\\.mitre\\.org$"
          "(www\\.)?exploit-db\\.com$"
          "0xdf\\.gitlab\\.io$"
          "nvd\\.nist\\.gov$"
        ];
      };
      engines = off [
        "brave"
        "wikidata"
        "google news"
        "google videos"
        "reuters"
        "solidtorrents"
        "kickass"
        "pinterest"
        "arch linux wiki"
      ] ++ on [
        "nixos wiki"
        "gitlab"
        "sourcehut"
        "crates.io"
        "lib.rs"
        "npm"
        "pkg.go.dev"
        "hackernews"
        "lobste.rs"
        "nyaa"
        "imdb"
        "openalex"
      ] ++ [
        {
          name = "google cse";
          weight = 2.0;
        }
        {
          name = "duckduckgo";
          weight = 1.5;
        }
        {
          name = "duckduckgo web";
          disabled = false;
          weight = 1.5;
        }
        {
          name = "yandex";
          disabled = false;
          weight = 0.8;
        }
        {
          name = "bing";
          disabled = false;
          weight = 0.5;
        }
        {
          name = "walmart";
          engine = "walmart";
          shortcut = "wm";
          timeout = 6.0;
          disabled = false;
        }
        (shopsearch "amazon" "az" "yandex" false [ "amazon.com" ])
        (shopsearch "stores" "shop" "duckduckgo" false stores)
        (shopsearch "stores google" "shopg" "google_cse" false stores)
        (shopsearch "stores yandex" "shopy" "yandex" false stores)
        {
          name = "bing shopping";
          engine = "bing_shopping";
          shortcut = "bs";
          timeout = 5.0;
          disabled = true;
        }
        (sitesearch "security web" "sec" "duckduckgo" false studySites)
        (sitesearch "security web google" "secg" "google_cse" false studySites)
        (sitesearch "security web yandex" "secy" "yandex" false studySites)
        (sitesearch "hacktricks" "ht" "yandex" true [ "book.hacktricks.wiki" "cloud.hacktricks.wiki" ])
        (sitesearch "gtfobins" "gtfo" "yandex" true [ "gtfobins.org" "gtfobins.github.io" ])
        (sitesearch "lolbas" "lol" "yandex" true [ "lolbas-project.github.io" ])
        (sitesearch "payloadsallthethings" "pat" "yandex" true [ "swisskyrepo.github.io" "github.com/swisskyrepo/PayloadsAllTheThings" ])
        (sitesearch "portswigger" "psw" "yandex" true [ "portswigger.net" ])
        (sitesearch "owasp" "owasp" "yandex" true [ "owasp.org" "cheatsheetseries.owasp.org" ])
        (sitesearch "mitre attack" "attack" "yandex" true [ "attack.mitre.org" ])
        (sitesearch "cwe" "cwe" "yandex" true [ "cwe.mitre.org" ])
        (sitesearch "exploit-db" "edb" "yandex" true [ "exploit-db.com" ])
        (sitesearch "writeups" "wu" "yandex" true [ "0xdf.gitlab.io" "ippsec.rocks" "infosecwriteups.com" "medium.com" ])
        (sitesearch "shrimpcat" "scat" "yandex" true [ "shrimpcat.chat" ])
        (sitesearch "bugbounty" "bounty" "yandex" true [ "hackerone.com" "bugcrowd.com" "intigriti.com" "yeswehack.com" "pentester.land" ])
        {
          name = "crt.sh";
          engine = "crtsh";
          shortcut = "crt";
          categories = [ "security" ];
          timeout = 20.0;
          disabled = true;
        }
        {
          name = "wayback";
          engine = "wayback";
          shortcut = "way";
          categories = [ "security" ];
          timeout = 20.0;
          disabled = true;
        }
        {
          name = "national vulnerability database";
          categories = [ "security" "it" ];
          disabled = false;
        }
        {
          name = "github";
          categories = [ "it" "repos" "security" ];
        }
      ];
    };
  };

  systemd.services.searx-init.script = lib.mkAfter ''
    ln -sf /etc/searxng/favicons.toml favicons.toml
  '';

  systemd.services.searx-secret = {
    description = "SearXNG secret key";
    before = [ "searx-init.service" ];
    requiredBy = [ "searx-init.service" ];
    serviceConfig = {
      Type = "oneshot";
      RemainAfterExit = true;
      UMask = "0077";
      StateDirectory = "searx-secret";
      StateDirectoryMode = "0700";
    };
    script = ''
      f=/var/lib/searx-secret/env
      [ -s "$f" ] || echo "SEARX_SECRET_KEY=$(${pkgs.openssl}/bin/openssl rand -hex 32)" > "$f"
    '';
  };

  systemd.services.searx = {
    wants = [ "network-online.target" ];
    after = [ "network-online.target" ];
    serviceConfig = {
      Restart = "on-failure";
      RestartSec = 3;
      PrivateTmp = true;
      PrivateDevices = true;
      ProtectSystem = "strict";
      ProtectHome = true;
      NoNewPrivileges = true;
      ProtectKernelTunables = true;
      ProtectKernelModules = true;
      ProtectControlGroups = true;
      RestrictNamespaces = true;
      RestrictRealtime = true;
      LockPersonality = true;
      SystemCallArchitectures = "native";
      CapabilityBoundingSet = "";
      RestrictAddressFamilies = [ "AF_INET" "AF_INET6" "AF_UNIX" "AF_NETLINK" ];
    };
  };

  environment.systemPackages = [ zen ];
}
