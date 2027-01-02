{ lib }:

let
  inherit (lib) types;
  optional = type: description: lib.mkOption {
    type = types.nullOr type;
    default = null;
    inherit description;
  };
  # Keep omitted fields out of the TOML so Koma supplies its own defaults.
  section = options: description: (optional (types.submodule { inherit options; }) description) // {
    apply = value: if value == null then null else lib.filterAttrs (_: v: v != null) value;
  };
  text = types.addCheck types.str (s: builtins.match "[[:space:]]*" s == null);
  scale = types.addCheck types.number (n: n >= 0.5 && n <= 2);
  bindings = types.attrsOf text;
in
{
  layout = section {
    default_width = optional (types.addCheck types.number (n: n > 0)) "Initial width for new komas (0 < n <= 1 for a fraction of available width, or > 1 for logical pixels).";
    width_presets = optional (types.nonEmptyListOf
      (types.addCheck types.number (n: n > 0 && n <= 1))) "Width presets as fractions of the available width.";
    width_step = optional (types.addCheck types.number (n: n > 0)) "Resize increment in logical pixels.";
    gap = optional (types.addCheck types.number (n: n >= 0)) "Gap between panels in logical pixels.";
    radius = optional (types.addCheck types.number (n: n >= 0)) "Corner radius of komas in logical pixels.";
    center_focused = optional (types.enum [ "never" "always" "on-overflow" "on_overflow" ]) "When to center the focused panel.";
  } "Panel layout.";

  web = section {
    search_engine = optional (types.enum [ "duckduckgo" "google" "brave" ]) "Palette search engine.";
    vimium_enabled = optional types.bool "Enable Vimium-style web navigation.";
    vimium_ignored_hosts = optional (types.listOf text) "Hostnames where Vimium-style web navigation is disabled.";
    vimium_hint_characters = optional text "Characters used for Vimium hint labels (at least 2 unique characters).";
  } "Web settings.";

  cache = section {
    thumbnails = optional types.bool "Persist Koma thumbnail snapshots to disk for non-private profiles.";
  } "Cache settings.";

  terminal = section {
    shell = optional text "Shell for new terminals.";
    session_prefixes = optional (types.listOf text) "Command prefixes used when duplicating terminal sessions.";
    session_list_command = optional text "Command listing existing sessions, one per line.";
  } "Terminal settings.";

  scale = section {
    web = optional scale "Initial web zoom.";
    terminal = optional scale "Initial terminal zoom.";
  } "Content scaling.";

  theme = section {
    appearance = optional (types.enum [ "dark" "light" "system" ]) "UI appearance.";
    accent = optional (types.strMatching "#?([[:xdigit:]]{6}|[[:xdigit:]]{8})") "Accent color in RGB or RGBA hex.";
  } "UI theme.";

  aliases = optional (types.attrsOf text) "Palette alias expansions keyed by alias name.";

  sheet_presets = optional (types.listOf (types.submodule {
    options = {
      name = lib.mkOption { type = text; description = "Preset name."; };
      komas = lib.mkOption { type = types.nonEmptyListOf text; description = "Palette inputs for the sheet."; };
    };
  })) "Sheet presets.";

  keybindings = section {
    global = optional bindings "Global bindings keyed by keystroke.";
    koma = optional bindings "Koma Mode bindings keyed by keystroke.";
    overview = optional bindings "Overview bindings keyed by keystroke.";
  } "Keyboard bindings.";
}
