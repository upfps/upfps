# UpFPS

[Русский](README.md) · [English](README.en.md) · **Español**

Programa gratuito para Windows 10 y 11 que prepara tu PC para jugar. En una sola ventana: modo de juego con un clic, programas en segundo plano, controladores, ajustes de Windows y de los propios juegos, batería e iluminación del ratón y los auriculares, temperaturas y una medición honesta de FPS «antes y después».

**[Descargar la última versión](../../releases/latest)** — el archivo `UpFPS_…_x64-setup.exe`. El instalador pregunta el idioma; luego puedes cambiarlo abajo en el menú lateral.

- Sin registro ni cuentas.
- Sin anuncios. La única excepción es la sección «VPN» sobre el servicio del autor. Sin ventanas emergentes.
- Sin instalaciones ocultas ni programas «asociados».
- No cambia nada sin que pulses un botón, y cada cambio se puede deshacer.
- Código abierto, licencia GPL-3.0.

## Qué hace

- **Modo de juego.** Cierra la basura en segundo plano, activa el plan de energía «Alto rendimiento» y el Modo de juego de Windows, apaga la grabación de video del juego en segundo plano (Xbox Game Bar). Después de jugar lo devuelve todo y vuelve a abrir los programas cerrados. Puede activarse solo cuando arranca un juego de la lista.
- **Procesos.** Muestra los programas pesados. Los procesos del sistema, los anticheats (Vanguard, EAC, BattlEye, FACEIT) y los antivirus nunca se muestran ni se cierran.
- **Controladores.** Clasifica los dispositivos en «crítico», «recomendado» y «no tocar». Instala controladores desde Windows Update y antes crea un punto de restauración. Para la tarjeta gráfica da un enlace al sitio de NVIDIA, AMD o Intel.
- **Ajustes de Windows.** Frecuencia del monitor, plan de energía, Modo de juego, grabación de video del juego en segundo plano, programación de GPU acelerada por hardware y más. Cada ajuste explica qué hace de verdad, da un consejo para este PC y tiene un botón «Revertir».
- **Ajustes de juegos.** Tres niveles — FPS máximos, Equilibrado y Calidad — para CS2, Fortnite, Dota 2, Deadlock, Rust, War Thunder, GTA V y Minecraft. Modifica el archivo de ajustes solo con el juego cerrado y antes guarda una copia. Para Valorant solo aconseja qué poner en el menú: UpFPS no toca los archivos de un juego protegido por Vanguard. En Minecraft avisa de los mods y paquetes de recursos por los que te banean en los servidores.
- **Dispositivos.** Batería de ratones Logitech, auriculares inalámbricos y dispositivos Bluetooth, DPI y frecuencia de sondeo del ratón, iluminación con OpenRGB.
- **Monitoreo.** Carga y temperatura de CPU y GPU, memoria, ping a los servidores de juego, medición de FPS «antes y después» con una imagen para compartir.
- **Preparación del PC.** Una sola revisión de todo. Si no hay nada que corregir, lo dice.

## Por qué necesita permisos de administrador

Sin ellos Windows no deja cerrar algunos programas en segundo plano, medir los FPS (PresentMon), instalar un controlador, cambiar la programación de la GPU ni leer la temperatura del procesador. El permiso se pide una vez, al instalar. Después el programa se abre sin la ventana «¿Quieres permitir que esta aplicación haga cambios?».

## Qué envía a internet

- Ping a los servidores de Valve (Estocolmo, Varsovia, Fráncfort, Viena, Ámsterdam): una solicitud ICMP normal sin datos sobre ti.
- Búsqueda de controladores en Windows Update, con las herramientas de Windows.
- Comprobación de actualizaciones de UpFPS en upfps.com o, si el sitio no responde, en GitHub. Se instalan solo con el botón.
- La sección «VPN» se conecta a servidores solo si pegas tu propia clave.
- «Lanzar un reto» no envía nada: la prueba va dentro del enlace que compartes.
- El ranking de jugadores solo recibe datos cuando pulsas «Enviar» en la ventana «Enviar al ranking»: el juego, la duración, los FPS medios y el 1% low antes/después, tu alias y reseña (si la escribes), el tipo de gráficos (integrada / portátil / escritorio) y un identificador aleatorio de instalación, para que un nuevo resultado reemplace el anterior. No hace falta correo. El autor revisa cada envío.

Nada más: ni estadísticas ni informes.

## Temperatura del procesador

Windows no da la temperatura del procesador sin un controlador: AIDA64, HWiNFO y CPU-Z también cargan los suyos para eso. UpFPS usa [PawnIO](https://pawnio.eu/), un controlador abierto al que se pasaron LibreHardwareMonitor y FanControl en lugar del vulnerable WinRing0. Se instala solo si aceptas —con una casilla en el instalador (desmarcada por defecto) o un botón en «Monitoreo»— y ahí mismo se desinstala; al desinstalar UpFPS te pregunta si quitarlo también. UpFPS solo le pide leer el sensor.

## Componentes de terceros

| Componente | Para qué | Licencia |
| --- | --- | --- |
| [PresentMon](https://github.com/GameTechDev/PresentMon) (Intel) | medición de FPS | MIT |
| [OpenRGB](https://openrgb.org/) 1.1 | iluminación | GPL-2.0 |
| [HeadsetControl](https://github.com/Sapd/HeadsetControl) 4.3.0 | batería de auriculares | GPL-3.0 |
| [Xray-core](https://github.com/XTLS/Xray-core) y Wintun | sección «VPN» | MPL-2.0, Wintun — licencia propia |
| [qrcode](https://github.com/soldair/node-qrcode) 1.5.4 y dijkstrajs 1.0.3 | código QR en la tarjeta del reto | MIT |
| [PawnIO](https://pawnio.eu/) 2.2.0 y PawnIO.Modules | temperatura del procesador | el instalador se distribuye sin cambios con permiso del autor; módulos — LGPL-2.1 |

Los textos de las licencias y los enlaces al código fuente están en `src-tauri/binaries/` y, tras instalar, en la carpeta `licenses`.

## Compilación

Necesitas Rust (MSVC), Visual Studio Build Tools con C++, Node.js LTS y WebView2.

```
npm install
npm run tauri dev     # desarrollo
npm run tauri build   # instalador
```

## Licencia

[GPL-3.0](LICENSE).
