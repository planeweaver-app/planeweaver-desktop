[English](README.md) · Español · [中文](README.zh-CN.md)

# planeweaver-desktop

El cliente de escritorio de Planeweaver: una ventana GPUI sobre la proyección
compartida. Carga un mapa de batalla, pinta la niebla, coloca fichas, muestra
la vista de los jugadores en una segunda salida y la transmite a un receptor
Cast.

La proyección —el documento, la niebla, la lista de dibujo y el renderizador
wgpu— viene de [`planeweaver-core`](https://github.com/planeweaver-app/planeweaver-core).
Este repositorio es la ventana, la interfaz, la captura de plataforma y el
emisor de transmisión.

| Crate | Qué es |
|---|---|
| `pw-desktop` | el armazón GPUI, la interfaz y el binario `planeweaver` |
| `pw-app` | la aplicación sin ventana: estado, herramientas, paneles, sesión |
| `pw-capture` | enumeración y captura de pantalla tras un solo trait |
| `pw-cast` | el modelo de receptor y los traits de transmisión (sin emisor) |

`tools/planeweaver-cast` es el emisor de transmisión: un **workspace de cargo
aparte con su propio lockfile**, para que `tvpipe` nunca entre en el
`Cargo.lock` principal de este repositorio. `tools/cast-matrix` es la matriz
de pruebas de dispositivos, también aparte. El fork `gpui-pre-windows`
incluido en `vendor/` hace que la compilación cruzada Linux→Windows tenga en
cuenta el objetivo; sus bytes de shader están versionados.

## Compilación

Rust estable 1.100 o superior, un controlador de GPU que funcione y, en Linux,
las cabeceras de desarrollo de X11/XKB y PipeWire.

```sh
tools/dev/build.sh                 # the app and the cast sender, one at a time
tools/dev/cargo.sh test --workspace
```

La compilación por defecto escribe `target/release/planeweaver`; el emisor
conserva su propio target. Una versión cruzada Linux→Windows es
`tools/dev/xwin-release.sh`; la compilación nativa compatible para Windows es
`build.ps1`.

El comportamiento completo, las teclas y los ganchos de prueba están en
[`crates/pw-desktop/README.md`](crates/pw-desktop/README.md).

## Licencia

AGPL-3.0-or-later. Los gráficos son CC BY 4.0; el nombre y el icono se rigen
por una [política de marcas](https://github.com/planeweaver-app/.github/blob/main/TRADEMARK.md).
