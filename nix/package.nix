{
  lib,
  rustPlatform,
  makeWrapper,
  pkg-config,
  libxkbcommon,
  fontconfig,
  grim,
  libnotify,
  slurp,
  xdg-utils,
  dejavu_fonts,
  makeFontsConf,
}:

rustPlatform.buildRustPackage {
  pname = "bitig";
  inherit ((lib.importTOML ../Cargo.toml).package) version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.lock
      ../Cargo.toml
      ../LICENSE
      ../assets/bitig.desktop
      ../assets/bitig.svg
      ../assets/tabler-icons-license.txt
      ../src
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;

  strictDeps = true;
  nativeBuildInputs = [
    makeWrapper
    pkg-config
  ];
  buildInputs = [ libxkbcommon ];

  # The tests draw the box, which takes a font.
  nativeCheckInputs = [ fontconfig ];
  env.FONTCONFIG_FILE = makeFontsConf { fontDirectories = [ dejavu_fonts ]; };

  postInstall = ''
    install -Dm644 assets/bitig.desktop -t $out/share/applications
    install -Dm644 assets/bitig.svg -t $out/share/icons/hicolor/scalable/apps
    install -Dm644 LICENSE assets/tabler-icons-license.txt -t $out/share/doc/bitig
    wrapProgram $out/bin/bitig --suffix PATH : ${
      lib.makeBinPath [
        fontconfig
        grim
        libnotify
        slurp
        xdg-utils
      ]
    }
  '';

  meta = {
    description = "Small box for writing notes and tasks into an Obsidian vault";
    homepage = "https://github.com/nullflake/bitig";
    license = lib.licenses.mit;
    mainProgram = "bitig";
    platforms = lib.platforms.linux;
  };
}
