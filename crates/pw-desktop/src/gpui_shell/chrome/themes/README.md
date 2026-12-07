# gpui-kit themes

These 21 JSON files are copied verbatim from **gpui-kit v0.12.0**, the version
this application pins:

- Source: <https://github.com/longbridge/gpui-kit/tree/v0.12.0/themes>
- Tag: `v0.12.0`
- Upstream project: <https://github.com/longbridge/gpui-kit>

The gpui-kit crate published on crates.io does not include its `themes/`
directory; the repository is the only source for these files.

## License

gpui-kit is distributed under the **Apache License, Version 2.0**
(<https://github.com/longbridge/gpui-kit/blob/v0.12.0/LICENSE-APACHE>).
The theme files are copied under that license. Each file keeps its own
`author` and `url` fields at the theme-set level, naming the upstream palette
it came from (iTerm2-Color-Schemes, Catppuccin, Gruvbox, Tokyo Night, Zed,
and so on); those notices are part of the copied data and must not be
stripped.

## Updating

1. Change the gpui-kit version in `crates/pw-desktop/Cargo.toml`.
2. Download the same 21 files from the matching tag, for example:

   ```sh
   for f in adventure alduin asciinema aurora ayu catppuccin everforest \
            fahrenheit flexoki gruvbox harper hybrid jellybeans kibble \
            macos-classic mellifluous molokai solarized spaceduck \
            tokyonight twilight; do
     curl -sL -o "crates/pw-desktop/src/gpui_shell/chrome/themes/$f.json" \
       "https://raw.githubusercontent.com/longbridge/gpui-kit/v0.12.0/themes/$f.json"
   done
   ```

3. Update the tag and URL above if the version changed.
4. Run the settings test (`every_shipped_theme_loads_and_keeps_its_name`).
   It fails if a file no longer parses or a theme name disappears; the
   Settings panel also names any file that could not be added, with the
   parser's reason.

`chrome/settings.rs` lists the files in `SHIPPED_THEMES`; add or remove an
entry there when the set changes.
