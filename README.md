# RustComp

Aplicación de escritorio para comparar listas de materiales de Syteline con archivos de placement FLEXA y NEXIM, o con otra revisión de BOM. La interfaz usa egui y eframe y el motor usa Polars y Calamine.

## Ejecutar desde el repositorio

```sh
cargo run --locked -p rust_comp_egui
cargo test --locked --workspace
```

Selecciona los Excel `.xlsx` desde la pestaña correspondiente. La aplicación asigna los archivos compatibles de forma automática cuando el rol es inequívoco. En **BOM**, asigna las revisiones como anterior y reciente. Cuando un placement tiene advertencias, puedes revisarlas antes de continuar. Si hay hallazgos, el CSV se guarda en la carpeta base indicada en **Menú → Configuración**, bajo `FLEXA`, `NEXIM` o `BOM` y una subcarpeta con el nombre del placement o del BOM reciente. La carpeta predeterminada es `RustComp/Resultados` dentro de los datos locales de la cuenta.

En Windows y X11 puedes arrastrar archivos a la ventana. Para probar XWayland en una sesión Wayland con XWayland habilitado:

```sh
env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET cargo run --locked -p rust_comp_egui
```

## Ejecutable de Windows

El flujo **Compilar ejecutable para Windows** genera el artefacto **RustComp-Windows-x64** en GitHub Actions. Descarga el ZIP de la ejecución y extrae `rust_comp_egui.exe`.

El registro de actividad se puede abrir desde **Menú → Actividad → Abrir registro**. En Windows se guarda en `%LOCALAPPDATA%\RustComp\actividad.log`. En Linux, se guarda en `$XDG_STATE_HOME/RustComp/actividad.log` o `~/.local/state/RustComp/actividad.log`.
