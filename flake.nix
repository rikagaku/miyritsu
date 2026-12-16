{
  description = "Miyritsu Discloud tooling: discloud-cli (npm) for uploading the bot to Discloud";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;

      discloud-cli = system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
        in
        pkgs.buildNpmPackage {
          pname = "discloud-cli";
          version = "2.11.2";

          # Published package already ships the compiled build/*.mjs files.
          src = pkgs.fetchurl {
            url = "https://registry.npmjs.org/discloud-cli/-/discloud-cli-2.11.2.tgz";
            hash = "sha256-ABiFEb+cLNXJZXdMIx66nIepLcgR2vREDHT1yevwqgU=";
          };

          nodejs = pkgs.nodejs_22;
          dontNpmBuild = true;
          npmFlags = [ "--ignore-scripts" ];
          npmDepsHash = "sha256-RUWPb0edZJ9acuv3MzUcA7znFo3CzTJSlbEG6yn8mHA=";

          postPatch = ''
            cp ${./nix/discloud-cli/package.json} package.json
            cp ${./nix/discloud-cli/package-lock.json} package-lock.json
          '';

          meta = {
            description = "CLI to manage apps on Discloud";
            homepage = "https://github.com/discloud/cli";
            license = pkgs.lib.licenses.asl20;
            mainProgram = "discloud";
          };
        };
    in
    {
      packages = forAllSystems (system:
        let package = discloud-cli system;
        in
        {
          discloud-cli = package;
          default = package;
        });

      devShells = forAllSystems (system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          package = self.packages.${system}.discloud-cli;
        in
        {
          default = pkgs.mkShell {
            packages = [
              package
              pkgs.python3
            ];
            shellHook = ''
              echo "discloud-cli $(discloud --version) available; run ./scripts/discloud-deploy"
            '';
          };
        });

      apps = forAllSystems (system: {
        default = {
          type = "app";
          program = "${self.packages.${system}.discloud-cli}/bin/discloud";
        };
      });
    };
}
