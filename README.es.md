[English](README.md) · Español · [中文](README.zh-CN.md)

# planeweaver-desktop

La mesa es el producto. Una campaña —sus mapas, sus personajes, sus notas—
pertenece a un mismo sitio, y cada jugador debería tener su propia ficha en
sus propias manos. Planeweaver se está construyendo para hacer
justamente eso, y el cliente de escritorio es la parte que hoy funciona.

El cliente de escritorio proyecta un mapa de batalla sobre una segunda
pantalla —un televisor, un proyector, un monitor que sobraba— mientras el
director de juego conserva la niebla, las fichas y las notas en el portátil.
La niebla es una cuadrícula de celdas, el pincel edita esa cuadrícula, y lo
que ven los jugadores es una **instantánea publicada** del documento y no la
copia de trabajo del director: por eso el proyector nunca muestra un
trazo que todavía se está pintando.

![El cliente de escritorio sobre un mapa de batalla, con la niebla pintada y el grupo sobre el mapa](docs/media/desktop-client.png)

## Conseguirlo

La primera prepublicación es la **v0.1.0-rc.1**. Cuando se publique, sus
archivos estarán en la página de Releases del repositorio, y
[`docs/release-notes/v0.1.0-rc.1.md`](docs/release-notes/v0.1.0-rc.1.md)
nombra cada uno y dice qué todavía no funciona. No hay versión estable, ni
paquete en un gestor de paquetes, ni actualización automática.

Para compilarlo desde el código, ver [Compilación](#compilación).

## Lo que la mesa es hoy

El cliente de escritorio abre una campaña y juega la sesión desde ella. Todo
lo de esta lista está en la aplicación en funcionamiento.

- **Campañas, mapas, personajes y notas en un mismo sitio.** Una campaña es
  una carpeta: sus mapas, sus personajes y sus notas. La pantalla inicial
  lista las campañas, abre una y muestra sus mapas, personajes y notas con
  sus recuentos.

  ![Una campaña en la pantalla inicial, con sus seis mapas](docs/media/campaign-library.png)

  La pantalla inicial es la misma ventana en otro modo, no una segunda
  aplicación: las campañas, la biblioteca y los atajos de teclado, con la
  carpeta del propio mapa.

  ![La pantalla inicial: las campañas, la biblioteca y los atajos de teclado](docs/media/start-screen.png)

- **Niebla de guerra de verdad.** Revela y oculta con un pincel, un círculo
  o un cuadrado, de cualquier tamaño, con deshacer. La niebla es una
  cuadrícula de celdas, dos bits de estado por celda, así que una niebla de
  4096×4096 sobre un mapa de 7000 píxeles cuesta 12 MB y se pinta en
  proporción al trazo y no al mapa.

- **Fichas que llevan a su personaje.** Una ficha tiene una imagen, una
  etiqueta, un tamaño en celdas de la cuadrícula, una rotación y una marca
  que dice si los jugadores pueden verla. La galería lee las imágenes de la
  carpeta `tokens/` del propio mapa.

  ![El panel de fichas, con la galería, las fichas de este mapa y el editor de la etiqueta](docs/media/token-panel.png)

- **Una vista de jugadores que es una instantánea.** La vista del director
  muestra la niebla con opacidad media, para que pueda ver a través de ella y
  preparar la siguiente sala. La imagen de los jugadores muestra la niebla
  *publicada* con opacidad total y solo las fichas que los jugadores pueden
  ver: una ficha marcada como oculta no está en la pantalla, ni atenuada.

  ![La imagen de los jugadores: solo las salas exploradas, el resto negro](docs/media/players-view.png)

- **Una segunda pantalla o un televisor.** El panel Compartir lleva la
  imagen de los jugadores a otra pantalla o a un receptor Chromecast. La
  ventana de los jugadores se abre a pantalla completa en el segundo monitor
  elegido donde la plataforma permite colocarla (Windows, macOS y X11; niri
  mediante su IPC incluso con una sola pantalla); en los demás compositores
  Wayland Planeweaver pide pantalla completa y el compositor elige la salida,
  así que el panel explica cómo moverla con un atajo o una regla del
  compositor. F11 alterna la pantalla completa en cualquiera de las dos
  ventanas. El emisor renderiza la vista
  publicada sin ventana y habla directamente con el receptor, así que el
  televisor recibe la proyección y no la imagen de una ventana que la
  contenga. Un Google TV es el receptor verificado.

  ![El panel Compartir, con pantallas y receptores en una sola lista](docs/media/share-panel.png)

- **Sin conexión primero.** No hacen falta cuenta, nube ni red para jugar
  una sesión. La campaña es una carpeta en el disco.

## En qué se está convirtiendo la plataforma

El cliente de escritorio es la mesa. El resto de la plataforma es lo que
permite que cada jugador tenga su propia ficha mientras la mesa corre, y
todavía no está escrito.

- **El compañero móvil.** Cada jugador abre su personaje en su propio
  teléfono: la ficha, los conjuros, sus propias notas y la ficha que mueve
  en el mapa compartido. El teléfono pide la sesión al escritorio; no
  guarda una copia de la campaña y nunca ve lo que los jugadores no deben
  ver. Es la siguiente pieza de trabajo, y aquí no hay ninguna imagen
  porque todavía no existe.
- **El cliente web y las sesiones en línea.** El mismo documento,
  renderizado en el canvas del navegador, para que una mesa que no está en
  la misma sala pueda jugar la misma campaña. El servidor opcional guarda
  documentos y alimenta una sesión en tiempo real; el cliente de escritorio
  nunca depende de él y nunca se queda esperando por él.
- **Personajes sincronizados entre dispositivos.** Una ficha de personaje
  que el director edita una vez y que todos los jugadores ven en su propia
  pantalla, con la ficha de la mesa siguiendo a la ficha del personaje.

Cómo encajan las piezas:

![La plataforma Planeweaver: el portátil del director, el proyector, el teléfono de cada jugador y una sesión en línea, todo sobre un mismo núcleo](docs/media/platform.png)

## Por dentro

La proyección —el documento, la niebla, la lista de dibujo y el renderizador
wgpu— viene de
[`planeweaver-core`](https://github.com/planeweaver-app/planeweaver-core).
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

### Requisitos

- Rust 1.100.1 o superior, instalado con [rustup](https://rustup.rs). El
  repositorio fija esa toolchain en `rust-toolchain.toml`.
- Un controlador de GPU que funcione: Vulkan u OpenGL.
- En Linux, las cabeceras de desarrollo de X11/XKB, PipeWire y fontconfig. La
  tarea de CI instala exactamente:
  ```sh
  sudo apt-get install libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
      libxcb-xkb-dev libx11-dev libx11-xcb-dev libpipewire-0.3-dev \
      libfontconfig1-dev mesa-vulkan-drivers
  ```
- En Windows, la toolchain MSVC (Visual Studio Build Tools con «Desktop
  development with C++») y [`build.ps1`](build.ps1).
- En macOS, [`packaging/macos/bundle.sh`](packaging/macos/bundle.sh) tras una
  compilación release. El paquete no está firmado y no se ha ejecutado en
  macOS.

### Compilación

La primera compilación descarga los crates del núcleo desde GitHub en la
revisión fijada en `Cargo.toml`; no hace falta nada más.

```sh
tools/dev/build.sh                 # the app and the cast sender, one at a time
tools/dev/cargo.sh test --workspace
```

La compilación por defecto escribe `target/release/planeweaver`; el emisor
conserva su propio target. Una versión cruzada Linux→Windows es
`tools/dev/xwin-release.sh`; la compilación nativa compatible para Windows es
`build.ps1`.

### Ejecutarlo

```sh
cargo run -p pw-desktop                      # the start screen: campaigns and their maps
cargo run -p pw-desktop -- map.png           # that map, in the editor
cargo run -p pw-desktop -- map.png --grid 140
cargo run -p pw-desktop -- --player-window   # a second window for the projector
cargo run -p pw-desktop -- --player-view     # start in the players' view
cargo run -p pw-desktop -- --maps ~/maps     # the library panel
cargo run -p pw-desktop -- --list-displays   # the screens, with their names
cargo run -p pw-desktop -- --dump shot.png   # the map and fog, offscreen, no chrome
```

El comportamiento completo, las teclas y los ganchos de prueba están en
[`crates/pw-desktop/README.md`](crates/pw-desktop/README.md). Las imágenes de
[`docs/media/`](docs/media/README.md) explican cómo se hizo cada una.

## Estado

El cliente de escritorio funciona y su autor lo usa a diario. **La primera
versión pública es la prepublicación `v0.1.0-rc.1`**, para Linux, Windows
y macOS; sus [notas de versión](docs/release-notes/v0.1.0-rc.1.md) son la
lista honesta de lo que hace y de lo que todavía no funciona. El compañero
móvil, el cliente web y las sesiones en línea son la plataforma que se está
construyendo, no programas que ya puedas ejecutar.

## Licencia

AGPL-3.0-or-later; el texto completo está en [`LICENSE`](LICENSE). Los
gráficos, incluida la marca Planeweaver, son CC BY 4.0, © Daniel Cancelas; el
nombre y el icono se rigen por una
[política de marcas](https://github.com/planeweaver-app/.github/blob/main/TRADEMARK.md).
El mapa de batalla de las imágenes es el *Spooky Mausoleum* de DiceGrimorium
y no queda cubierto por esta licencia.

Los informes de seguridad van por el canal privado de vulnerabilidades de
GitHub; ver [`SECURITY.md`](SECURITY.md).
