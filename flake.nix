{
  description = "Koma - horizontal strip workspace for Web and Terminal";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      darwinPkgs = nixpkgs.legacyPackages.aarch64-darwin;
      linuxPkgs = nixpkgs.legacyPackages.x86_64-linux;
      version = "0.13.0";
      hash = "sha256-dBCfde/YSbq59/4xG7ZAKZZ+bcjXmLKwCzI4thmMPVk=";
      koma = darwinPkgs.stdenvNoCC.mkDerivation {
        pname = "koma";
        inherit version;

        src = darwinPkgs.fetchurl {
          url = "https://github.com/nekonata-team/koma/releases/download/v${version}/Koma-${version}-arm64.zip";
          inherit hash;
        };

        nativeBuildInputs = [ darwinPkgs.unzip ];

        sourceRoot = ".";
        unpackPhase = ''
          unzip -q "$src" -x '__MACOSX/*' -d .
        '';

        dontConfigure = true;
        dontBuild = true;
        dontStrip = true;
        dontFixup = true;

        installPhase = ''
          runHook preInstall
          mkdir -p "$out/Applications" "$out/bin"
          cp -R Koma.app "$out/Applications/"
          ln -s "$out/Applications/Koma.app/Contents/Resources/koma" "$out/bin/koma"
          runHook postInstall
        '';

        meta = {
          description = "Horizontal strip workspace for Web and Terminal";
          homepage = "https://github.com/nekonata-team/koma";
          platforms = [ "aarch64-darwin" ];
          mainProgram = "koma";
        };
      };

      linuxLibs = with linuxPkgs; [
        alsa-lib
        at-spi2-atk
        at-spi2-core
        atk
        cairo
        cups
        dbus
        expat
        fontconfig
        freetype
        glib
        gtk3
        libdrm
        libgbm
        libglvnd
        libpulseaudio
        libx11
        libxcb
        libxcomposite
        libxcursor
        libxdamage
        libxext
        libxfixes
        libxi
        libxkbcommon
        libxrandr
        libxshmfence
        mesa
        nspr
        nss
        openssl
        pango
        stdenv.cc.cc.lib
        systemd
        vulkan-loader
        wayland
      ];
    in
    {
      homeModules.koma = import ./nix/home-manager.nix { inherit self; };

      packages.aarch64-darwin = {
        default = koma;
        inherit koma;
      };

      devShells.x86_64-linux.default = linuxPkgs.mkShell {
        nativeBuildInputs = with linuxPkgs; [
          actionlint
          ast-grep
          betterleaks
          cargo
          cargo-deny
          cargo-machete
          cargo-nextest
          clippy
          git
          hk
          kache
          just
          lychee
          nodejs
          nushell
          pkg-config
          pnpm
          rustc
          rustfmt
          taplo
          zig
          zizmor
        ];

        buildInputs = linuxLibs;

        shellHook = ''
          if [ -f hk.pkl ] && git ls-files --error-unmatch -- hk.pkl crates/koma-app/Cargo.toml >/dev/null 2>&1; then
            hk install
          fi
        '';

        LD_LIBRARY_PATH = linuxPkgs.lib.makeLibraryPath linuxLibs;
        RUSTC_WRAPPER = "kache";
        LIBGHOSTTY_VT_SYS_OPTIMIZE = "ReleaseFast";
      };
    };
}
