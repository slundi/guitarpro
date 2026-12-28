# NixOS module: the guitar-io score viewer (`score_server`) as a systemd
# service.
#
#   services.guitar-io = {
#     enable = true;
#     openFirewall = true;
#     supplementaryGroups = [ "music" ];   # a group that can read the scores
#     settings = {
#       host = "0.0.0.0";
#       root = "/srv/music/scores";
#     };
#   };
#
# `settings` is written to a `score_server.toml` (same keys as the CLI flags,
# see web_server/src/config.rs) passed with `--config`. Unknown keys are
# passed through, so new server options need no module change.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.guitar-io;
  settingsFormat = pkgs.formats.toml { };

  stateDir = "/var/lib/guitar-io";
  cacheDir = "/var/cache/guitar-io";
  defaultRoot = "${stateDir}/scores";

  isAbsolute = path: lib.hasPrefix "/" path;

  # The server only accepts an IP address for `host`, not a host name.
  isIpAddress =
    host: builtins.match "[0-9]{1,3}(\\.[0-9]{1,3}){3}" host != null || lib.hasInfix ":" host;
  isLoopback = host: host == "::1" || lib.hasPrefix "127." host;

  # Files the service writes: their folder is made writable when it's not
  # one of the service's own state/cache folders.
  databases = lib.filter builtins.isString [
    cfg.settings.favorites
    cfg.settings.index
    cfg.settings.musicbrainz
  ];
  ownDir = path: lib.hasPrefix "${stateDir}/" path || lib.hasPrefix "${cacheDir}/" path;
  # Editing metadata writes the scores themselves.
  extraWritableDirs =
    map dirOf (lib.filter (path: !ownDir path) databases)
    ++ lib.optional (cfg.settings.allow_edit && !ownDir cfg.settings.root) cfg.settings.root;

  # Paths the service reads; any under a home folder needs ProtectHome
  # relaxed to read-only instead of hiding /home entirely.
  readPaths = [
    cfg.settings.root
  ]
  ++ cfg.settings.audio_roots
  ++ lib.optional (cfg.settings.soundfont != null) cfg.settings.soundfont;
  inHome =
    path:
    lib.any (prefix: lib.hasPrefix prefix path) [
      "/home/"
      "/root/"
      "/run/user/"
    ];

  privilegedPort = cfg.settings.port < 1024;

  # TOML has no null: unset optional keys are left out of the file.
  finalSettings = lib.filterAttrsRecursive (_: value: value != null) cfg.settings;
in
{
  options.services.guitar-io = {
    enable = lib.mkEnableOption "the guitar-io score viewer web server (`score_server`)";

    package = lib.mkOption {
      type = lib.types.package;
      default = pkgs.callPackage ./package.nix { };
      defaultText = lib.literalMD "`score_server` built from the guitar-io repository";
      description = "The `score_server` package to run.";
    };

    settings = lib.mkOption {
      default = { };
      description = ''
        Contents of the `score_server.toml` config file. Keys mirror the
        server's CLI flags; any key not listed here is passed through.
        Paths must be absolute.
      '';
      type = lib.types.submodule {
        freeformType = settingsFormat.type;
        options = {
          host = lib.mkOption {
            type = lib.types.str;
            default = "127.0.0.1";
            example = "0.0.0.0";
            description = "IP address to listen on (not a host name).";
          };

          port = lib.mkOption {
            type = lib.types.port;
            default = 3000;
            description = "TCP port to listen on.";
          };

          root = lib.mkOption {
            type = lib.types.str;
            default = defaultRoot;
            example = "/srv/music/scores";
            description = ''
              Folder the viewer may open scores from and index. The service
              only reads it: make it readable by the service, e.g. through a
              group listed in {option}`services.guitar-io.supplementaryGroups`.
            '';
          };

          audio_roots = lib.mkOption {
            type = lib.types.listOf lib.types.str;
            default = [ ];
            example = [ "/srv/music/audio" ];
            description = ''
              Folders of audio files to play along the scores. The service
              only reads them: make them readable by it, e.g. through a group
              listed in {option}`services.guitar-io.supplementaryGroups`.
              Indexing them needs the library index.
            '';
          };

          soundfont = lib.mkOption {
            type = lib.types.nullOr lib.types.str;
            default = null;
            example = lib.literalExpression ''"''${pkgs.soundfont-fluid}/share/soundfonts/FluidR3_GM2-2.sf2"'';
            description = ''
              SoundFont (`.sf2` / `.sf3`) for playback. When unset, the first
              one in `${stateDir}/soundfonts/` is used, else the frontend's
              bundled font.
            '';
          };

          index = lib.mkOption {
            type = lib.types.either (lib.types.enum [ false ]) lib.types.str;
            default = "${cacheDir}/index.db";
            description = "Library index (search) database, or `false` to disable search.";
          };

          favorites = lib.mkOption {
            type = lib.types.str;
            default = "${stateDir}/library.db";
            description = "Favorites and recent files database.";
          };

          musicbrainz = lib.mkOption {
            type = lib.types.either (lib.types.enum [ false ]) lib.types.str;
            default = "${stateDir}/musicbrainz.db";
            description = ''
              MusicBrainz metadata database (covers, artist and song
              details), or `false` to disable it. User data: filling it
              takes hours, so it lives with the favorites, not in the cache.
            '';
          };

          allow_edit = lib.mkOption {
            type = lib.types.bool;
            default = false;
            description = ''
              Let clients edit score metadata (title, artist…) and merge
              tracks in the files
              under {option}`services.guitar-io.settings.root`, which the
              service may then write: the folders must be writable by it
              (e.g. group-writable for a group in
              {option}`services.guitar-io.supplementaryGroups`). An edited
              file is replaced, so it ends up owned by the service's
              dynamic user; its first version is kept as `<name>.bak`.
            '';
          };

          watch = lib.mkOption {
            type = lib.types.bool;
            default = false;
            description = ''
              Keep the library index up to date by itself: catch up at
              startup, then index the files added, changed or removed under
              {option}`services.guitar-io.settings.root` as it happens (open
              pages list and announce the new ones). Needs the index; a
              large library may need a higher
              `fs.inotify.max_user_watches`.
            '';
          };
        };
      };
    };

    openFirewall = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Open {option}`services.guitar-io.settings.port` in the firewall.";
    };

    supplementaryGroups = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      example = [ "music" ];
      description = ''
        Extra groups for the service's dynamic user, typically one that can
        read {option}`services.guitar-io.settings.root`.
      '';
    };

    logLevel = lib.mkOption {
      type = lib.types.str;
      default = "info";
      example = "web_server=debug,info";
      description = "Log filter (`RUST_LOG`, tracing EnvFilter syntax).";
    };

    configFile = lib.mkOption {
      type = lib.types.package;
      internal = true;
      readOnly = true;
      default = settingsFormat.generate "score_server.toml" finalSettings;
      description = "The generated `score_server.toml`.";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = isIpAddress cfg.settings.host;
        message = "services.guitar-io.settings.host must be an IP address, got '${cfg.settings.host}'.";
      }
      {
        assertion = isAbsolute cfg.settings.root;
        message = "services.guitar-io.settings.root must be an absolute path, got '${cfg.settings.root}'.";
      }
      {
        assertion = lib.all isAbsolute cfg.settings.audio_roots;
        message = "services.guitar-io.settings.audio_roots must be absolute paths.";
      }
      {
        assertion = cfg.settings.soundfont == null || isAbsolute cfg.settings.soundfont;
        message = "services.guitar-io.settings.soundfont must be an absolute path.";
      }
      {
        assertion = lib.all isAbsolute databases;
        message = "services.guitar-io.settings.index, .favorites and .musicbrainz must be absolute paths.";
      }
    ];

    warnings = lib.optional (cfg.openFirewall && isLoopback cfg.settings.host) ''
      services.guitar-io.openFirewall is set but the server listens on
      ${cfg.settings.host} only; set services.guitar-io.settings.host to
      "0.0.0.0" (or "::") to reach it from the network.
    '';

    networking.firewall.allowedTCPPorts = lib.mkIf cfg.openFirewall [ cfg.settings.port ];

    systemd.services.guitar-io = {
      description = "guitar-io score viewer";
      wantedBy = [ "multi-user.target" ];
      after = [ "network.target" ];

      environment = {
        RUST_LOG = cfg.logLevel;
        # The server's default folders (`guitar-io/` under these) then land
        # in its own state and cache folders: e.g. SoundFonts dropped in
        # /var/lib/guitar-io/soundfonts/ are found.
        XDG_DATA_HOME = "/var/lib";
        XDG_CACHE_HOME = "/var/cache";
      };

      serviceConfig = {
        ExecStart = "${lib.getExe' cfg.package "score_server"} --no-open --config ${cfg.configFile}";
        # The server shuts down gracefully on Ctrl+C only.
        KillSignal = "SIGINT";
        Restart = "on-failure";

        DynamicUser = true;
        SupplementaryGroups = cfg.supplementaryGroups;
        StateDirectory = [
          "guitar-io"
        ]
        ++ lib.optional (cfg.settings.root == defaultRoot) "guitar-io/scores";
        CacheDirectory = "guitar-io";
        WorkingDirectory = stateDir;
        ReadWritePaths = map (dir: "-${dir}") extraWritableDirs;
        UMask = "0077";

        # Binding a port below 1024 is the only privilege it may need.
        AmbientCapabilities = lib.optional privilegedPort "CAP_NET_BIND_SERVICE";
        CapabilityBoundingSet = if privilegedPort then [ "CAP_NET_BIND_SERVICE" ] else "";
        PrivateUsers = !privilegedPort;

        ProtectHome = if lib.any inHome readPaths then "read-only" else true;
        ProtectSystem = "strict";
        PrivateTmp = true;
        PrivateDevices = true;
        ProtectClock = true;
        ProtectControlGroups = true;
        ProtectHostname = true;
        ProtectKernelLogs = true;
        ProtectKernelModules = true;
        ProtectKernelTunables = true;
        ProtectProc = "invisible";
        ProcSubset = "pid";
        NoNewPrivileges = true;
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        RestrictNamespaces = true;
        RestrictRealtime = true;
        RestrictSUIDSGID = true;
        RemoveIPC = true;
        RestrictAddressFamilies = [
          "AF_INET"
          "AF_INET6"
          "AF_UNIX"
        ];
        SystemCallArchitectures = "native";
        SystemCallFilter = [
          "@system-service"
          "~@privileged"
          "~@resources"
        ];
      };
    };
  };
}
