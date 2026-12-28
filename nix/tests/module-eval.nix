# Evaluation tests for the `services.guitar-io` NixOS module: each case
# evaluates a whole NixOS system (no VM, nothing built) and checks the
# generated systemd unit, firewall, assertions, warnings and config file.
#
#   nix build .#checks.x86_64-linux.nixos-module
#
# The check derivation only exists when every case passes; otherwise
# evaluation fails with the list of failing cases.
{
  nixpkgs,
  pkgs,
  module,
}:
let
  inherit (nixpkgs) lib;

  # A stand-in so the cases don't depend on building score_server.
  stubPackage = pkgs.writeShellScriptBin "score_server" "exit 0";

  evalSystem =
    modules:
    (lib.nixosSystem {
      modules = [
        module
        {
          nixpkgs.pkgs = pkgs;
          boot.isContainer = true;
          system.stateVersion = "25.11";
        }
      ]
      ++ modules;
    }).config;

  # A system with the service enabled, plus `extra` options for it.
  withService =
    extra:
    evalSystem [
      {
        services.guitar-io = {
          enable = true;
          package = stubPackage;
        }
        // extra;
      }
    ];

  unit = config: config.systemd.services.guitar-io;
  serviceConfig = config: (unit config).serviceConfig;
  failedAssertions =
    config: map (entry: entry.message) (lib.filter (entry: !entry.assertion) config.assertions);
  # The value `pkgs.formats.toml` serialises (its structured-attrs input).
  writtenSettings = config: config.services.guitar-io.configFile.value;
  # Whether evaluating `value` fails (e.g. an option type error).
  fails = value: !(builtins.tryEval (builtins.deepSeq value value)).success;

  defaults = withService { };

  tests = {
    testDisabledByDefault = {
      expr = (evalSystem [ ]).systemd.services ? guitar-io;
      expected = false;
    };

    testDefaultsPassAllAssertions = {
      expr = failedAssertions defaults;
      expected = [ ];
    };

    testDefaultsHaveNoWarnings = {
      expr = defaults.warnings;
      expected = [ ];
    };

    testStartsAtBoot = {
      expr = {
        inherit (unit defaults) wantedBy after;
      };
      expected = {
        wantedBy = [ "multi-user.target" ];
        after = [ "network.target" ];
      };
    };

    testExecStartRunsTheServerWithTheGeneratedConfig = {
      expr = (serviceConfig defaults).ExecStart;
      expected = "${stubPackage}/bin/score_server --no-open --config ${defaults.services.guitar-io.configFile}";
    };

    testDefaultSettingsFile = {
      expr = writtenSettings defaults;
      expected = {
        host = "127.0.0.1";
        port = 3000;
        root = "/var/lib/guitar-io/scores";
        audio_roots = [ ];
        index = "/var/cache/guitar-io/index.db";
        favorites = "/var/lib/guitar-io/library.db";
        musicbrainz = "/var/lib/guitar-io/musicbrainz.db";
        allow_edit = false;
        watch = false;
      };
    };

    testWatchIsWritten = {
      expr = (writtenSettings (withService { settings.watch = true; })).watch;
      expected = true;
    };

    testAudioRootsAreWrittenAndReadableInHome = {
      expr =
        let
          config = withService { settings.audio_roots = [ "/home/me/Music" ]; };
        in
        {
          inherit (writtenSettings config) audio_roots;
          inherit (serviceConfig config) ProtectHome;
        };
      expected = {
        audio_roots = [ "/home/me/Music" ];
        ProtectHome = "read-only";
      };
    };

    testRelativeAudioRootIsRejected = {
      expr = failedAssertions (withService {
        settings.audio_roots = [ "music" ];
      });
      expected = [ "services.guitar-io.settings.audio_roots must be absolute paths." ];
    };

    testUnsetSoundfontIsLeftOut = {
      expr = (writtenSettings defaults) ? soundfont;
      expected = false;
    };

    testSoundfontIsWritten = {
      expr =
        (writtenSettings (withService {
          settings.soundfont = "/srv/fonts/gm.sf3";
        })).soundfont;
      expected = "/srv/fonts/gm.sf3";
    };

    testUnknownKeysPassThrough = {
      expr =
        (writtenSettings (withService {
          settings.future_key = "kept";
        })).future_key;
      expected = "kept";
    };

    testIndexCanBeDisabled = {
      expr =
        (writtenSettings (withService {
          settings.index = false;
        })).index;
      expected = false;
    };

    testMusicbrainzCanBeDisabled = {
      expr =
        (writtenSettings (withService {
          settings.musicbrainz = false;
        })).musicbrainz;
      expected = false;
    };

    testMusicbrainzOutsideTheServiceFoldersIsWritable = {
      expr =
        (serviceConfig (withService {
          settings.musicbrainz = "/srv/guitar/musicbrainz.db";
        })).ReadWritePaths;
      expected = [ "-/srv/guitar" ];
    };

    testRelativeMusicbrainzIsRejected = {
      expr = failedAssertions (withService {
        settings.musicbrainz = "musicbrainz.db";
      });
      expected = [
        "services.guitar-io.settings.index, .favorites and .musicbrainz must be absolute paths."
      ];
    };

    testIndexTrueIsRejected = {
      expr = fails (
        writtenSettings (withService {
          settings.index = true;
        })
      );
      expected = true;
    };

    testRunsAsAHardenedDynamicUser = {
      expr = {
        inherit (serviceConfig defaults)
          DynamicUser
          ProtectSystem
          ProtectHome
          PrivateTmp
          PrivateUsers
          NoNewPrivileges
          CapabilityBoundingSet
          AmbientCapabilities
          UMask
          KillSignal
          ;
      };
      expected = {
        DynamicUser = true;
        ProtectSystem = "strict";
        ProtectHome = true;
        PrivateTmp = true;
        PrivateUsers = true;
        NoNewPrivileges = true;
        CapabilityBoundingSet = "";
        AmbientCapabilities = [ ];
        UMask = "0077";
        KillSignal = "SIGINT";
      };
    };

    testStateAndCacheDirectories = {
      expr = {
        inherit (serviceConfig defaults) StateDirectory CacheDirectory ReadWritePaths;
      };
      expected = {
        StateDirectory = [
          "guitar-io"
          "guitar-io/scores"
        ];
        CacheDirectory = "guitar-io";
        ReadWritePaths = [ ];
      };
    };

    testCustomRootSkipsTheScoresFolder = {
      expr =
        (serviceConfig (withService {
          settings.root = "/srv/scores";
        })).StateDirectory;
      expected = [ "guitar-io" ];
    };

    testXdgFoldersPointAtTheServiceFolders = {
      expr = {
        inherit ((unit defaults).environment) XDG_DATA_HOME XDG_CACHE_HOME RUST_LOG;
      };
      expected = {
        XDG_DATA_HOME = "/var/lib";
        XDG_CACHE_HOME = "/var/cache";
        RUST_LOG = "info";
      };
    };

    testLogLevelSetsRustLog = {
      expr =
        (unit (withService {
          logLevel = "web_server=debug";
        })).environment.RUST_LOG;
      expected = "web_server=debug";
    };

    testDatabasesOutsideTheServiceFoldersAreWritable = {
      expr =
        (serviceConfig (withService {
          settings.favorites = "/srv/guitar/library.db";
          settings.index = "/var/cache/guitar-io/index.db";
        })).ReadWritePaths;
      expected = [ "-/srv/guitar" ];
    };

    testEditingMakesTheRootWritable = {
      expr =
        let
          edited = withService {
            settings.root = "/home/alice/scores";
            settings.allow_edit = true;
          };
        in
        {
          inherit (serviceConfig edited) ReadWritePaths ProtectHome;
          allow_edit = (writtenSettings edited).allow_edit;
        };
      expected = {
        ReadWritePaths = [ "-/home/alice/scores" ];
        # read-only, not hidden: ReadWritePaths can open a path below it.
        ProtectHome = "read-only";
        allow_edit = true;
      };
    };

    testEditingTheDefaultRootNeedsNoExtraPath = {
      expr =
        (serviceConfig (withService {
          settings.allow_edit = true;
        })).ReadWritePaths;
      expected = [ ];
    };

    testRootUnderHomeMakesHomeReadOnly = {
      expr =
        (serviceConfig (withService {
          settings.root = "/home/alice/scores";
        })).ProtectHome;
      expected = "read-only";
    };

    testSoundfontUnderHomeMakesHomeReadOnly = {
      expr =
        (serviceConfig (withService {
          settings.soundfont = "/home/alice/fonts/gm.sf2";
        })).ProtectHome;
      expected = "read-only";
    };

    testPrivilegedPortGetsOnlyTheBindCapability = {
      expr = {
        inherit
          (serviceConfig (withService {
            settings.port = 80;
          }))
          AmbientCapabilities
          CapabilityBoundingSet
          PrivateUsers
          ;
      };
      expected = {
        AmbientCapabilities = [ "CAP_NET_BIND_SERVICE" ];
        CapabilityBoundingSet = [ "CAP_NET_BIND_SERVICE" ];
        PrivateUsers = false;
      };
    };

    testSupplementaryGroups = {
      expr =
        (serviceConfig (withService {
          supplementaryGroups = [ "music" ];
        })).SupplementaryGroups;
      expected = [ "music" ];
    };

    testFirewallClosedByDefault = {
      expr = lib.elem 3000 defaults.networking.firewall.allowedTCPPorts;
      expected = false;
    };

    testOpenFirewallOpensTheConfiguredPort = {
      expr =
        (withService {
          openFirewall = true;
          settings.host = "0.0.0.0";
          settings.port = 8080;
        }).networking.firewall.allowedTCPPorts;
      expected = [ 8080 ];
    };

    testOpenFirewallOnLoopbackWarns = {
      expr = lib.length (withService { openFirewall = true; }).warnings;
      expected = 1;
    };

    testIpv6HostIsAccepted = {
      expr = failedAssertions (withService {
        settings.host = "::";
      });
      expected = [ ];
    };

    testHostNameIsRejected = {
      expr = failedAssertions (withService {
        settings.host = "localhost";
      });
      expected = [ "services.guitar-io.settings.host must be an IP address, got 'localhost'." ];
    };

    testRelativeRootIsRejected = {
      expr = failedAssertions (withService {
        settings.root = "scores";
      });
      expected = [ "services.guitar-io.settings.root must be an absolute path, got 'scores'." ];
    };

    testRelativeSoundfontIsRejected = {
      expr = failedAssertions (withService {
        settings.soundfont = "gm.sf3";
      });
      expected = [ "services.guitar-io.settings.soundfont must be an absolute path." ];
    };

    testRelativeDatabaseIsRejected = {
      expr = failedAssertions (withService {
        settings.favorites = "library.db";
      });
      expected = [
        "services.guitar-io.settings.index, .favorites and .musicbrainz must be absolute paths."
      ];
    };

    testDefaultPackageIsScoreServer = {
      expr = lib.getExe (evalSystem [ { services.guitar-io.enable = true; } ]).services.guitar-io.package;
      expected = "${pkgs.callPackage ../package.nix { }}/bin/score_server";
    };
  };

  failures = lib.runTests tests;
in
if failures == [ ] then
  pkgs.runCommand "guitar-io-module-eval" { } ''
    echo "${toString (lib.length (lib.attrNames tests))} guitar-io module eval tests passed" > "$out"
  ''
else
  throw "guitar-io module eval tests failed:\n${lib.generators.toPretty { } failures}"
