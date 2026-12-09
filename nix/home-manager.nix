{ self }:
{ config, lib, pkgs, ... }:

let
  cfg = config.programs.koma;
  toml = pkgs.formats.toml { };
in
{
  options.programs.koma = {
    enable = lib.mkEnableOption "Koma";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default or
        (throw "Set programs.koma.package to a Koma package for ${pkgs.stdenv.hostPlatform.system}.");
      defaultText = lib.literalExpression "koma.packages.\${pkgs.stdenv.hostPlatform.system}.default";
      description = "Koma package to install.";
    };

    settings = lib.mkOption {
      type = lib.types.submodule { options = import ./settings.nix { inherit lib; }; };
      apply = lib.filterAttrs (_: value: value != null);
      default = { };
      description = "Settings for koma/config.toml. An empty set leaves the file unmanaged.";
    };
  };

  config = lib.mkIf cfg.enable {
    home.packages = [ cfg.package ];
    xdg.configFile = lib.mkIf (cfg.settings != { }) {
      "koma/config.toml".source = toml.generate "koma-config.toml" cfg.settings;
    };

    home.activation.reloadKoma = lib.hm.dag.entryAfter [ "linkGeneration" ] ''
      run --quiet "${cfg.package}/bin/koma" settings reload --all ||
        warnEcho "Koma settings reload failed"
    '';
  };
}
