# gpui-pre-windows 0.3.15 cross-build patch

This is a vendored copy of `gpui-pre-windows` 0.3.15 from crates.io
(Apache-2.0; see `LICENSE-APACHE`), used through the root `[patch.crates-io]`.

There are two behavioural changes.

`build.rs`:

- Shader generation is decided by the **target**, not the build host:
  `CARGO_CFG_TARGET_OS == "windows"` and the target's
  `CARGO_CFG_DEBUG_ASSERTIONS`.
- A Windows-host release build still runs `fxc` exactly as before.
- A non-Windows host release build copies the checked-in `shaders_bytes.rs`
  into `OUT_DIR`, because there is no `fxc` in a Linux cross toolchain.

`src/window.rs`:

- A normal window whose `titlebar` is `Some` with
  `appears_transparent: false` now gets `WS_CAPTION` in its style. The
  Windows backend already set `hide_title_bar = false` for that case, so
  `WM_NCCALCSIZE` uses `DefWindowProc` and the system caption remains. Before
  this, only `WindowKind::Dialog` received `WS_CAPTION`, so a normal window
  had no caption, drag area, or close/minimize/maximize controls.

`shaders_bytes.rs` was generated from `src/shaders.hlsl` with shader model
`vs_4_1` / `ps_4_1` and optimisation level 3, using the Windows SDK
10.0.19041 `d3dcompiler_47.dll` through Wine. The one-off generator called
`D3DCompile` with `D3DCOMPILE_OPTIMIZATION_LEVEL3` and
`D3D_COMPILE_STANDARD_FILE_INCLUDE`; it is not part of the build. Two
independent compilations produced byte-for-byte identical constants; the
checked-in file, including its provenance header, has SHA-256
`5117033f87bb9b8c08247624d0445216996e112ce173e649e47443e1594fe14f`.

Remove this patch when `gpui-pre-windows` makes its shader step target-aware.
