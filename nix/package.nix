# `score_server`, the guitar-io web viewer, with the frontend embedded.
#
# The frontend is NOT built here: `web_server/frontend/dist/` is committed
# (rebuilt with `pnpm build` before each commit), and the `embed` feature
# bundles it into the binary, so no node/pnpm is needed in the build.
{
  lib,
  cacert,
  rustPlatform,
}:
let
  root = ../.;
  webServerToml = builtins.fromTOML (builtins.readFile ../web_server/Cargo.toml);

  # Only what cargo needs: every workspace member must be present for the
  # workspace to resolve, even though only `web_server` is built. `test/`
  # holds score fixtures the web_server tests read.
  src = lib.fileset.toSource {
    inherit root;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../cli
      ../desktop
      ../ffi
      ../guitarpro
      ../renderer
      ../renderer_wasm
      ../test
      (lib.fileset.difference ../web_server ../web_server/frontend)
      ../web_server/frontend/dist
    ];
  };
in
rustPlatform.buildRustPackage {
  pname = "score-server";
  inherit (webServerToml.package) version;
  inherit src;

  cargoLock.lockFile = ../Cargo.lock;

  cargoBuildFlags = [
    "--package"
    "web_server"
    "--bin"
    "score_server"
  ];
  cargoTestFlags = [
    "--package"
    "web_server"
  ];
  buildFeatures = [ "embed" ];
  # The MusicBrainz tests make an HTTPS client, which needs root certificates;
  # the build sandbox has none.
  nativeCheckInputs = [ cacert ];

  meta = {
    inherit (webServerToml.package) description;
    homepage = webServerToml.package.repository;
    license = lib.licenses.mit;
    mainProgram = "score_server";
    platforms = lib.platforms.unix;
  };
}
