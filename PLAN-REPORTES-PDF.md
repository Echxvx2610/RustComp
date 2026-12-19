# Plan de generación de reportes PDF para RustComp

## Objetivo

Generar un PDF de **Feeder Setup** por máquina y lado a partir de los XML que exporta Fuji FLEXA. La primera fase cubre la selección, validación y exportación. La impresión se abordará en una fase posterior.

## Flujo de referencia en Python

1. **Guardar Device PDF** seleccionaba varios XML y filtraba los archivos `FeederReportHead` y `FeederReportUnit`. Los agrupaba por lado `T` o `B` y consumía las listas en orden. Ese emparejamiento podía mezclar máquinas y lados aunque la cantidad de archivos coincidiera.
2. Las plantillas `FeederReportHead.xsl` y `FeederReportUnit.xsl` convertían los XML en cabecera y tabla. El conversor añadía el logo y un código de barras **Code 128**. El valor del código era `JobName_JobRevision_McName_Lado`. El nombre de salida usaba la receta base, la revisión, la máquina y el lado.
3. Playwright convertía el HTML en PDF con Chromium. El código de barras dependía de un script remoto y los informes se guardaban en una ruta fija de la unidad `H:`.
4. La impresión se iniciaba a partir de PDF ya generados. Python extraía el texto, aplicaba reglas de paginación para CP y QP, añadía páginas en blanco cuando correspondía, fusionaba los documentos y los enviaba a imprimir en Windows.

Archivos de referencia local en `core/base_python/comparador/`.

- `app.py`, métodos `guardar_devices_pdf`, `convertir_html_a_pdf` e `imprimir_devices`.
- `tools/convertir_xlm_html.py`, transformación y código de barras.
- `tools/html_to_pdf.py`, ejemplo de conversión. La implementación usada por la interfaz vive en `app.py`.
- `tools/auto_print.py`, preparación e impresión de PDF.
- `ui/resources/devices_flexa/Definition/`, plantillas XSL y hoja de estilos de Fuji.
- `ui/resources/devices_flexa/job0117/`, muestra local de validación.

`bom_check.py` pertenece al flujo de comparación de Excel. La generación de reportes parte de los XML del job.

## Muestra verificada

`job0117` contiene **16 XML de Feeder Setup, distribuidos en 8 pares completos**. También contiene archivos de placement, boquillas y tiempos, que quedan fuera de esta fase. El primer `Header` y el primer `Unit` de estos archivos contienen etiquetas.

| Máquina | Alimentadores BOTTOM | Alimentadores TOP |
| --- | ---: | ---: |
| CP64321 | 71 | 33 |
| CP64322 | 52 | 37 |
| QP3-21 | 9 | 9 |
| QP3-22 | 14 | 11 |

## Plan de implementación

1. **Seleccionar y validar.** Añadir **Menú → Reportes → Generar Device PDF**. Permitir seleccionar una carpeta de job o varios XML. Emparejar `Head` con `Unit` por carpeta de origen, máquina y lado. Mostrar pares listos, incompletos y duplicados antes de exportar.
2. **Leer el contenido.** Separar las etiquetas de los datos y usar los XSL locales como referencia para los campos, las columnas y el orden. La tabla se ordena por `ModuleNum` y `DisplayOrder` cuando esos datos están presentes. Mantener el valor del Code 128 y la convención de nombres del flujo anterior.
3. **Generar los PDF de Fuji.** Aplicar las plantillas XSL y el CSS originales a los XML, insertar el logo y el Code 128 local en el HTML y convertirlo a PDF. Cristian revisará visualmente un reporte CP y uno QP contra la salida anterior.
4. **Integrar la exportación.** Guardar una carpeta de reportes PDF en `config.json`, separada de la carpeta de CSV. Ejecutar la generación en segundo plano, mostrar el progreso y presentar el resultado por archivo. Pedir confirmación antes de reemplazar un PDF existente.
5. **Validar en Windows.** Generar los ocho PDF de `job0117` sin conexión. Verificar máquina, lado, cantidad de filas y lectura del código de barras. Probar la selección en distinto orden, un par incompleto, un archivo duplicado y una carpeta de salida sin permisos.

## Formato aprobado y puesta en marcha

Se conserva el formato de Fuji mediante el flujo XML → HTML → PDF. En **Menú → Configuración → Reportes e impresión**, elige la carpeta de salida y la carpeta `Definition` que contiene las dos plantillas XSL y el CSS de Feeder Setup. En Windows se detecta la ruta habitual de Fuji si está presente.

La generación utiliza Windows PowerShell para aplicar XSL y Edge o Chrome para producir PDF. En Linux utiliza `xsltproc` y Chrome, Chromium o Edge. El Code 128 se dibuja en el HTML sin conexión. Las plantillas se leen de la instalación o copia local de Fuji.

Los PDF se organizan por receta bajo la salida elegida, con el nombre `receta_revision_maquina_lado.pdf`. La selección de impresora, las reglas de doble cara, las páginas en blanco y la impresión del paquete quedan para la siguiente fase.


## Validación realizada

- La prueba del lote en Linux generó ocho PDF con las plantillas locales. Se comprobó el texto de máquina, lado y total de alimentadores en los ejemplos CP64321 BOTTOM y QP3-21 TOP.
- Pendientes la comparación visual con los documentos originales, el escaneo del Code 128 y la prueba de generación con PowerShell y el navegador en Windows.
