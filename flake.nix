{
  description = "Koma - horizontal strip workspace for Web and Terminal";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      darwinPkgs = nixpkgs.legacyPackages.aarch64-darwin;
      linuxPkgs = nixpkgs.legacyPackages.x86_64-linux;
      version = "0.14.0";
      darwinHash = "sha256-Hks5mqOimnCaaGWruZRXQuNkbdJZeyYqSxtH3uaLXtY=";
      linuxHash = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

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

      komaDarwin = darwinPkgs.stdenvNoCC.mkDerivation {
        pname = "koma";
        inherit version;

        src = darwinPkgs.fetchurl {
          url = "https://github.com/nekonata-team/koma/releases/download/v${version}/Koma-${version}-arm64.zip";
          hash = darwinHash;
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

      komaLinux = linuxPkgs.stdenvNoCC.mkDerivation {
        pname = "koma";
        inherit version;

        src = linuxPkgs.fetchurl {
          url = "https://github.com/nekonata-team/koma/releases/download/v${version}/Koma-${version}-linux-x64.tar.gz";
          hash = linuxHash;
        };

        nativeBuildInputs = [
          linuxPkgs.autoPatchelfHook
          linuxPkgs.makeWrapper
        ];

        buildInputs = linuxLibs;
        runtimeDependencies = linuxLibs;

        sourceRoot = "Koma";

        dontConfigure = true;
        dontBuild = true;

        installPhase = ''
          runHook preInstall
          mkdir -p "$out/lib/koma" "$out/bin" "$out/share/applications" "$out/share/icons/hicolor/1024x1024/apps"
          cp -R ./* "$out/lib/koma/"
          ln -s "$out/lib/koma/resources/koma" "$out/bin/koma"
          makeWrapper "$out/lib/koma/Koma" "$out/bin/koma-desktop" \
            --add-flags "--ozone-platform-hint=auto"
          cp "$out/lib/koma/resources/app/dist/assets/icon_1024.png" "$out/share/icons/hicolor/1024x1024/apps/koma.png"
          cat > "$out/share/applications/koma.desktop" <<'EOF'
[Desktop Entry]
Name=Koma
Comment=Horizontal strip workspace for Web and Terminal
Exec=koma-desktop %U
Icon=koma
Terminal=false
Type=Application
Categories=Development;Utility;
StartupWMClass=Koma
EOF
          runHook postInstall
        '';

        meta = {
          description = "Horizontal strip workspace for Web and Terminal";
          homepage = "https://github.com/nekonata-team/koma";
          platforms = [ "x86_64-linux" ];
          mainProgram = "koma";
        };
      };
    in
    {
      homeModules.koma = import ./nix/home-manager.nix { inherit self; };

      packages.aarch64-darwin = {
        default = komaDarwin;
        koma = komaDarwin;
      };

      packages.x86_64-linux = {
        default = komaLinux;
        koma = komaLinux;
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
