{ zen-browser, nixpkgs-unstable, dev-filter }:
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
  engines = "http://127.0.0.1:8890";
  tools = pkgs.callPackage ./tools.nix { };
  hashcatModes = pkgs.runCommand "hashcat-modes.json" { } ''
    HOME=$TMPDIR XDG_DATA_HOME=$TMPDIR XDG_CACHE_HOME=$TMPDIR XDG_CONFIG_HOME=$TMPDIR \
      ${hashcat}/bin/hashcat --hash-info --machine-readable | sed -n '/^{/,$p' \
      | ${pkgs.jq}/bin/jq -c 'with_entries(select(.value.is_deprecated | not)) | map_values({name, example_hash: .example_hash[0:200], length: (.example_hash | length)})' \
      > $out
  '';
  jsonEngine = name: shortcut: path: extra: {
    inherit name shortcut;
    engine = "json_engine";
    search_url = "${engines}/${path}";
    results_query = "results";
    url_query = "url";
    title_query = "title";
    content_query = "content";
    thumbnail_query = "thumbnail";
    no_result_for_http_status = [ 400 ];
    enable_http = true;
  } // extra;
  sitesearchIn = categories: name: shortcut: base: disabled: sites:
    jsonEngine name shortcut "site?q={query}&lang={lang}&base=${lib.replaceStrings [ "_" ] [ "+" ] base}&sites=${lib.concatStringsSep "," sites}" {
      inherit disabled categories;
      timeout = 6.0;
    };
  # Site lists go through Yandex: each one sent to Google too got Google suspended for the main search.
  weigh = weight: names: map (name: { inherit name weight; }) names;
  # Copycat and SEO spam hosts from https://github.com/quenhus/uBlock-Origin-dev-filter (data/*.txt, uBlacklist lines "*://host/*"; path-only entries skipped).
  spamHosts = lib.unique (lib.concatMap (list:
    lib.concatMap (line:
      let m = builtins.match "[*]://([*][.])?([^/*]+)/[*][[:space:]]*" line;
      in lib.optional (m != null) (lib.elemAt m 1))
      (lib.splitString "\n" (builtins.readFile "${dev-filter}/data/${list}.txt")))
    [ "github_copycats" "npm_copycats" "seo_spam" "stackoverflow_copycats" "wikipedia_copycats" ]);
  # One pattern instead of one per host: the plugin runs every pattern on every result.
  spamPattern = "(^|\\.)(${lib.concatMapStringsSep "|" lib.escapeRegex spamHosts})$";
  hardened = {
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
  # Google drops site: terms past about 32 words, so each list stays at 10 sites.
  practiceSites = [
    "tryhackme.com"
    "hackthebox.com"
    "hackthissite.org"
    "picoctf.org"
    "overthewire.org"
    "root-me.org"
    "pwn.college"
    "cryptohack.org"
    "ctftime.org"
    "vulnhub.com"
  ];
  docsSites = [
    "book.hacktricks.wiki"
    "gtfobins.org"
    "gtfobins.github.io"
    "lolbas-project.github.io"
    "swisskyrepo.github.io"
    "portswigger.net"
    "cheatsheetseries.owasp.org"
    "owasp.org"
    "attack.mitre.org"
    "ired.team"
  ];
  exploitSites = [
    "exploit-db.com"
    "rapid7.com/db"
    "sploitus.com"
    "packetstormsecurity.com"
    "0xdf.gitlab.io"
    "ippsec.rocks"
    "infosecwriteups.com"
    "ctftime.org/writeups"
    "security.stackexchange.com"
    "nmap.org"
  ];
  itAnswers = [
    "unix.stackexchange.com"
    "serverfault.com"
    "stackoverflow.com"
    "superuser.com"
    "askubuntu.com"
    "discourse.nixos.org"
    "bbs.archlinux.org"
    "github.com"
  ];
  itDocs = [
    "wiki.archlinux.org"
    "man7.org"
    "docs.rs"
    "doc.rust-lang.org"
    "wiki.nixos.org"
    "nixos.org"
    "docs.python.org"
    "en.cppreference.com"
    "learn.microsoft.com"
    "developer.mozilla.org"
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
    defaultPref("browser.startup.page", 3);
    defaultPref("zen.pinned-tab-manager.restore-pinned-tabs-to-pinned-url", true);

    const ready = browser =>
      browser.currentURI.spec === home && !browser.webProgress?.isLoadingDocument;

    const focusBar = win => win.gURLBar.select();

    const whenHome = (win, browser, skip, tries = 0) => {
      if (win.closed || tries > 60 || win.gURLBar.hasAttribute("breakout-extend")) {
        return;
      }
      if (browser && win.gBrowser.selectedBrowser !== browser) {
        return;
      }
      const current = browser || win.gBrowser.selectedBrowser;
      if (ready(current) && !skip(win)) {
        focusBar(win);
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
        substituteInPlace searx/templates/simple/results.html \
          --replace-fail '<div id="urls" role="main">' ${lib.escapeShellArg ("<div id=\"urls\" role=\"main\">\n" + builtins.readFile ./searxng-artex.html + builtins.readFile ./searxng-tools.html + builtins.readFile ./searxng-hashid.html + builtins.readFile ./searxng-shop.html)}
      '';
    });
    environmentFile = "/var/lib/searx-secret/env";
    faviconsSettings.favicons.cfg_schema = 1;
    settings = {
      use_default_settings = true;
      general.instance_name = "Search";
      server = {
        bind_address = "127.0.0.1";
        port = 8888;
        secret_key = "$SEARX_SECRET_KEY";
        limiter = false;
        public_instance = false;
        image_proxy = true;
        method = "GET";
        # Keeps result pages and proxied pictures out of Zen's disk cache; history still records the searches.
        default_http_headers."Cache-Control" = "no-store";
      };
      search = {
        safe_search = 0;
        autocomplete = "duckduckgo";
        favicon_resolver = "duckduckgo";
        default_lang = "en-US";
        formats = [ "html" "json" ];
      };
      ui = {
        query_in_title = true;
        center_alignment = true;
      };
      plugins."searx.plugins.oa_doi_rewrite.SXNGPlugin".active = true;
      hostnames = {
        low_priority = [
          "^(.*\\.)?quora\\.com$"
          "^(.*\\.)?answers\\.com$"
          "^(.*\\.)?ehow\\.com$"
          "^(.*\\.)?softonic\\.[a-z.]+$"
          "^(.*\\.)?brainly\\.[a-z.]+$"
          "^(.*\\.)?chegg\\.com$"
          "^(.*\\.)?coursehero\\.com$"
          "^(.*\\.)?geeksforgeeks\\.org$"
          "^(.*\\.)?w3schools\\.com$"
          "^(.*\\.)?tutorialspoint\\.com$"
          "^(.*\\.)?javatpoint\\.com$"
        ];
        remove = [ "^(.*\\.)?pinterest\\.[a-z.]+$" spamPattern ];
        high_priority = [
          "^(.*\\.)?wikipedia\\.org$"
          "^wiki\\.archlinux\\.org$"
          "^wiki\\.nixos\\.org$"
          "^search\\.nixos\\.org$"
          "^(.*\\.)?github\\.com$"
          "^(.*\\.)?stackoverflow\\.com$"
          "^(.*\\.)?stackexchange\\.com$"
          "^developer\\.mozilla\\.org$"
          "^book\\.hacktricks\\.wiki$"
          "^gtfobins\\.github\\.io$"
          "^gtfobins\\.org$"
          "^portswigger\\.net$"
          "^(.*\\.)?owasp\\.org$"
          "^attack\\.mitre\\.org$"
          "^(www\\.)?exploit-db\\.com$"
          "^0xdf\\.gitlab\\.io$"
          "^nvd\\.nist\\.gov$"
          "^(.*\\.)?tryhackme\\.com$"
          "^(.*\\.)?hackthebox\\.com$"
          "^(.*\\.)?hackthissite\\.org$"
          "^(.*\\.)?picoctf\\.org$"
          "^overthewire\\.org$"
          "^(www\\.)?root-me\\.org$"
          "^ctftime\\.org$"
          "^man7\\.org$"
          "^docs\\.rs$"
          "^doc\\.rust-lang\\.org$"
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
        "yandex images"
        "openverse"
        "imgur"
        "artstation"
        "odysee"
        "microsoft learn"
        "codeberg"
      ] ++ [
        # Package and news sites only match names, so plain questions in IT go to Q&A and docs first.
      ] ++ weigh 0.3 [ "crates.io" "lib.rs" "docker hub" "npm" "pypi" "pkg.go.dev" "hackernews" "lobste.rs" "hoogle" "gentoo" "codeberg" "gitlab" "sourcehut" ]
        ++ weigh 1.5 [ "stackoverflow" "askubuntu" "superuser" "nixos wiki" ]
        ++ weigh 0.5 [ "mdn" "microsoft learn" ]
        ++ [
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
        (jsonEngine "best prices" "buy" "shopping?q={query}&page={pageno}&lang={lang}&sites=${lib.concatStringsSep "," stores}" {
          categories = [ "shopping" ];
          paging = true;
          timeout = 9.0;
          disabled = false;
        })
        (jsonEngine "walmart" "wm" "walmart?q={query}&page={pageno}" {
          categories = [ "shopping" ];
          paging = true;
          timeout = 6.0;
          disabled = true;
        })
        (shopsearch "amazon" "az" "yandex" true [ "amazon.com" ])
        (shopsearch "stores" "shop" "duckduckgo" true stores)
        (shopsearch "stores google" "shopg" "google_cse" true stores)
        (shopsearch "stores yandex" "shopy" "yandex" true stores)
        (jsonEngine "bing shopping" "bs" "bing-shopping?q={query}" {
          categories = [ "shopping" ];
          timeout = 5.0;
          disabled = true;
        })
        (sitesearch "hacking practice" "hp" "google_cse" true practiceSites)
        (sitesearch "hacking practice yandex" "hpy" "yandex" false practiceSites)
        (sitesearch "security web" "sec" "duckduckgo" true docsSites)
        (sitesearch "security web google" "secg" "google_cse" true docsSites)
        (sitesearch "security web yandex" "secy" "yandex" false docsSites)
        (sitesearch "exploits and writeups" "xw" "google_cse" true exploitSites)
        (sitesearch "exploits and writeups yandex" "xwy" "yandex" false exploitSites)
        (sitesearch "tryhackme" "thm" "google_cse" true [ "tryhackme.com" ])
        (sitesearch "hackthebox" "htb" "google_cse" true [ "hackthebox.com" ])
        (sitesearch "hackthissite" "hts" "google_cse" true [ "hackthissite.org" ])
        (sitesearch "ctf" "ctf" "google_cse" true [ "ctftime.org" "picoctf.org" "ctf101.org" "trailofbits.github.io/ctf" ])
        (sitesearchIn [ "it" ] "it docs" "itd" "google_cse" true itDocs)
        (sitesearchIn [ "it" ] "it docs yandex" "ity" "yandex" false itDocs)
        (sitesearchIn [ "it" ] "it answers yandex" "itq" "yandex" false itAnswers)
        {
          name = "media.ccc.de";
          categories = [ "videos" "security" ];
          disabled = false;
        }
        {
          name = "mojeek";
          inactive = false;
          disabled = false;
          weight = 0.5;
        }
        {
          name = "mojeek images";
          inactive = false;
          disabled = false;
        }
        {
          name = "mwmbl";
          disabled = false;
          weight = 0.7;
        }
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
        (jsonEngine "crt.sh" "crt" "crtsh?q={query}" {
          categories = [ "security" ];
          timeout = 20.0;
          disabled = true;
        })
        (jsonEngine "wayback" "way" "wayback?q={query}" {
          categories = [ "security" ];
          timeout = 20.0;
          disabled = true;
        })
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
    wants = [ "network-online.target" "searxng-engines.service" ];
    after = [ "network-online.target" "searxng-engines.service" ];
    serviceConfig = hardened // {
      Restart = "on-failure";
      RestartSec = 3;
    };
  };

  systemd.services.searxng-engines = {
    description = "SearXNG engines";
    wantedBy = [ "multi-user.target" ];
    wants = [ "network-online.target" ];
    after = [ "network-online.target" ];
    environment.HASHCAT_MODES = "${hashcatModes}";
    serviceConfig = hardened // {
      ExecStart = "${tools}/bin/searxng-engines";
      DynamicUser = true;
      Restart = "on-failure";
      RestartSec = 3;
      MemoryMax = "256M";
      RestrictAddressFamilies = [ "AF_INET" "AF_INET6" "AF_UNIX" ];
    };
  };

  environment.systemPackages = [ zen ];
}
