<p align="center">
  <img src="docs/brand/banner-memocho.png" alt="Memocho, editor de texto" width="90%">
</p>

<div align="center">

[![Release](https://img.shields.io/badge/release-1.0.0-green)](https://github.com/TheKeiki/Memocho/releases/tag/v1.0.0)
[![License](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
[![Toolkit](https://img.shields.io/badge/toolkit-GPUI_Kit-orange)](https://gpui-kit.com/)

</div>

<p align="center"><a href="README.md">English</a> · <b>Español</b></p>

# Memocho

Un editor de texto moderno y ligero con un diseño conocido para Linux y macOS.

Memocho toma **como base [Notepads](https://github.com/0x7c13/Notepads) de 0x7c13** y lo reinterpreta para hacer una versión compatible con distribuciones Linux y macOS usando Rust.

## Características

* Diseño conocido por usuarios de Windows.
* Estúpidamente rápido y ligero.
* Inícialo desde la línea de comandos escribiendo `memocho` o `memocho ruta/del/archivo`.
* Soporte de escritura multilínea.
* Búsqueda extendida.
* Búsqueda web.
* Vista previa en tiempo real de Markdown integrada.
* Visor de diferencias integrado (previsualiza tus cambios).
* Autoguardado de la sesión, incluido lo que no has guardado, y varias ventanas.

## Capturas

<p align="center">
  <img src="docs/screenshots/screen-1.png" alt="Ventana principal de Memocho" width="90%">
</p>
<p align="center">
  <img src="docs/screenshots/screen-2.png" alt="Vista previa de Markdown" width="90%">
</p>
<p align="center">
  <img src="docs/screenshots/screen-3.png" alt="Cambio de tema de color" width="90%">
</p>

## Atajos de teclado

| Acción | Linux | macOS |
|---|---|---|
| Nueva pestaña | `Ctrl+N` o `Ctrl+T` | `Cmd+N` o `Cmd+T` |
| Nueva ventana | `Ctrl+Shift+N` | `Cmd+Shift+N` |
| Ir a la pestaña 1 a 9 | `Ctrl+1` a `Ctrl+9` | `Cmd+1` a `Cmd+9` |
| Agregar un cursor | `Alt` + clic | `Option` + clic |
| Vista previa de Markdown | `Alt+P` | `Option+P` |
| Ver cambios | `Alt+D` | `Option+D` |

La lista completa está en [Atajos de teclado](docs/shortcuts.es.md). En algunas Macs, las teclas `F2` y `F5` se usan junto con `fn`.

## Instalación en macOS

Memocho requiere macOS 15 Sequoia o posterior. Funciona en Macs con Apple Silicon e Intel.

1. Descarga `Memocho-1.0.0.dmg` desde [Releases](https://github.com/TheKeiki/Memocho/releases).
2. Ábrelo y arrastra **Memocho** a la carpeta **Aplicaciones**.

### La primera vez que lo abras

Memocho no está certificado (*notarizado*) por Apple, porque eso requiere una cuenta de desarrollador de pago. Por eso macOS lo bloquea la primera vez y avisa que no puede comprobar si contiene software malicioso. Para permitirlo:

1. Abre Memocho desde **Aplicaciones**. Cuando salga el aviso, haz clic en **Listo**. No elijas **Trasladar al basurero**.
2. Ve al menú Apple → **Configuración del Sistema** → **Privacidad y seguridad**.
3. Baja hasta la sección **Seguridad**. Junto al mensaje sobre Memocho, haz clic en **Abrir de todos modos**.
4. Confirma e ingresa la contraseña de tu Mac.

Solo hay que hacerlo una vez; después Memocho se abre con doble clic, como cualquier otra app. Es posible que macOS lo vuelva a pedir al instalar una versión nueva.

- **¿No aparece el botón?** Intenta abrir Memocho otra vez y regresa a esa pantalla. Apple solo lo muestra durante una hora, aproximadamente, después de cada intento.
- **¿La Mac es del trabajo o de la escuela?** Puede que el administrador no permita abrir apps sin certificar.

Haz esto solo si descargaste Memocho desde este repositorio. Apple explica el proceso en [Abrir apps en la Mac de forma segura](https://support.apple.com/es-mx/102445). Si prefieres no hacerlo, también puedes compilarlo desde el código: con Xcode y [Rust](https://rustup.rs) instalados, ejecuta `./scripts/bundle-dev-macos.sh`.

## Instalación en Linux

Memocho funciona en Wayland y necesita un controlador de Vulkan, que casi todas las distros con escritorio ya incluyen.

| Tu distro | Opción recomendada |
|---|---|
| Nobara 44, Fedora 44 o posteriores | RPM |
| Cualquier otra | Flatpak, o compilarlo |

Descarga el RPM o el Flatpak desde [Releases](https://github.com/TheKeiki/Memocho/releases).

### Fedora y Nobara

```bash
sudo dnf install ./memocho-1.0.0-1.fc44.x86_64.rpm
```

Para desinstalarlo:

```bash
sudo dnf remove memocho
```

### Flatpak, para cualquier distro

Si tu distro no trae Flatpak, sigue primero los pasos de [flatpak.org](https://flatpak.org/setup/). Después:

```bash
flatpak install --user ./memocho-1.0.0.flatpak
```

El Flatpak solo tiene acceso a tu carpeta personal. Los archivos que estén fuera de ella, como los de una USB, se abren y se guardan desde el diálogo de archivos, pero no se pueden renombrar desde Memocho.

Para desinstalarlo junto con sus ajustes y su sesión:

```bash
flatpak uninstall --user --delete-data io.github.TheKeiki.Memocho
```

### Compilar desde el código

Hace falta Rust 1.100 o posterior. Primero instala lo necesario para tu distro.

**Fedora y Nobara**

```bash
sudo dnf install git rust cargo gcc pkgconf-pkg-config libxkbcommon-devel wayland-devel freetype-devel fontconfig-devel desktop-file-utils
```

**Debian 13 y Ubuntu 24.04 o posteriores**

El Rust de sus repositorios es anterior al que pide Memocho, así que se instala con `rustup`.

```bash
sudo apt install git rustup build-essential pkg-config libxkbcommon-dev libwayland-dev libfreetype-dev libfontconfig-dev desktop-file-utils
```

```bash
rustup default stable
```

**Arch**

```bash
sudo pacman -Syu --needed git rust base-devel libxkbcommon wayland freetype2 fontconfig desktop-file-utils
```

**openSUSE Tumbleweed**

```bash
sudo zypper install git rust cargo gcc pkgconf-pkg-config libxkbcommon-devel wayland-devel freetype2-devel fontconfig-devel desktop-file-utils
```

Luego, en cualquiera de ellas:

```bash
git clone https://github.com/TheKeiki/Memocho.git
```

```bash
cd Memocho && ./scripts/install-dev-linux.sh
```

Esto compila Memocho y lo agrega a tu menú de aplicaciones, solo para tu usuario. No borres la carpeta `Memocho`, porque el programa se queda ahí. Para quitarlo del menú:

```bash
./scripts/install-dev-linux.sh --remove
```

## Créditos y licencia

- Memocho © 2026 Keiki.
- Basado en [Notepads](https://github.com/0x7c13/Notepads) © 2019-2024 Jackie (Jiaqi) Liu

Licencia MIT. Consulta [LICENSE](LICENSE) y [NOTICE](NOTICE).
