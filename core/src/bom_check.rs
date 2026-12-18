use calamine::{Data, Reader, Xlsx, open_workbook};
use polars::prelude::*;

// ---------------------------------------------------------------------------
// Tipos internos para la inferencia de columnas
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum ColumnType {
    Float,
    Int,
    Bool,
    String, // también cubre mezclas de tipos incompatibles (fallback seguro)
}

#[derive(Debug)]
enum InferError {}

/// Metadatos de una columna de Excel junto con sus celdas ya parseadas.
struct ExcelColumn {
    name: String,
    data: Vec<Data>,
    column_type: ColumnType,
}

// ---------------------------------------------------------------------------
// Inferencia de tipo
// ---------------------------------------------------------------------------

/// Determina el tipo más específico que puede representar todas las celdas
/// no vacías de una columna. En caso de mezcla numérica (Int + Float) se
/// promueve a Float. Si hay cualquier String mezclado con números se promueve
/// a String (columna heterogénea → todo se serializa como texto).
fn infer_column_type(column: &[Data]) -> Result<ColumnType, InferError> {
    let mut has_int = false;
    let mut has_float = false;
    let mut has_string = false;
    let mut has_bool = false;

    for cell in column {
        match cell {
            // Celdas vacías no aportan información de tipo
            Data::Empty => continue,

            Data::Float(_) => has_float = true,
            Data::Int(_) => has_int = true,
            Data::String(_) => has_string = true,
            Data::Bool(_) => has_bool = true,

            // Fechas y tipos exóticos: promovemos a String para no perder datos
            _ => has_string = true,
        }
    }

    // Columna completamente vacía: la tratamos como String para mantener
    // la estructura del DataFrame (misma cantidad de columnas que headers).
    if !has_int && !has_float && !has_string && !has_bool {
        return Ok(ColumnType::String);
    }

    // Bool puro
    if has_bool && !has_int && !has_float && !has_string {
        return Ok(ColumnType::Bool);
    }

    // Numérico puro: Int o Float (Int + Float → Float por precisión)
    if !has_string && !has_bool {
        if has_float {
            return Ok(ColumnType::Float);
        }
        return Ok(ColumnType::Int);
    }

    // Mezcla que incluye String: fallback seguro a String
    Ok(ColumnType::String)
}

// ---------------------------------------------------------------------------
// Conversión de columna a Series de Polars
// ---------------------------------------------------------------------------

/// Convierte los datos crudos de calamine en un [`Series`] de Polars.
/// Se usan tipos `Option<T>` para representar celdas vacías como `null`.
fn column_to_series(col: &ExcelColumn) -> Series {
    let name: PlSmallStr = col.name.as_str().into();

    match col.column_type {
        ColumnType::Int => {
            let values: Vec<Option<i64>> = col
                .data
                .iter()
                .map(|cell| match cell {
                    Data::Int(v) => Some(*v),
                    // Un Float en columna Int ocurre con números como 1.0; lo casteamos
                    Data::Float(v) => Some(*v as i64),
                    _ => None,
                })
                .collect();
            Series::new(name, values)
        }

        ColumnType::Float => {
            let values: Vec<Option<f64>> = col
                .data
                .iter()
                .map(|cell| match cell {
                    Data::Float(v) => Some(*v),
                    Data::Int(v) => Some(*v as f64),
                    _ => None,
                })
                .collect();
            Series::new(name, values)
        }

        ColumnType::Bool => {
            let values: Vec<Option<bool>> = col
                .data
                .iter()
                .map(|cell| match cell {
                    Data::Bool(v) => Some(*v),
                    _ => None,
                })
                .collect();
            Series::new(name, values)
        }

        // String es el fallback: cualquier variante se serializa con Display
        ColumnType::String => {
            let values: Vec<Option<String>> = col
                .data
                .iter()
                .map(|cell| match cell {
                    Data::String(v) => Some(v.clone()),
                    Data::Int(v) => Some(v.to_string()),
                    Data::Float(v) => Some(v.to_string()),
                    Data::Bool(v) => Some(v.to_string()),
                    Data::Empty => None,
                    // Otros tipos raros (DateTime, etc.) → representación de debug
                    other => Some(format!("{other:?}")),
                })
                .collect();
            Series::new(name, values)
        }
    }
}

// ---------------------------------------------------------------------------
// Función pública
// ---------------------------------------------------------------------------

/// Lee la primera hoja de un archivo `.xlsx` e infiere el tipo de cada columna
/// para construir y retornar un [`DataFrame`] de Polars.
///
/// # Errores
/// Devuelve [`PolarsError`] si no se puede armar el DataFrame (por ejemplo,
/// columnas con longitudes distintas).
pub fn read_excel(path: &str) -> Result<DataFrame, PolarsError> {
    // --- 1. Abrir el workbook y leer la primera hoja ---
    let mut workbook: Xlsx<_> = open_workbook(path).map_err(|e| PolarsError::IO {
        error: std::sync::Arc::new(std::io::Error::other(format!(
            "No fue posible abrir el archivo XLSX '{path}': {e}"
        ))),
        msg: None,
    })?;

    let range = workbook
        .worksheet_range_at(0)
        .ok_or_else(|| PolarsError::NoData("El Excel no contiene hojas".into()))?
        .map_err(|error| {
            PolarsError::ComputeError(
                format!("No se pudo leer la primera hoja de '{path}': {error}").into(),
            )
        })?;

    let mut iter_rows = range.rows();
    let headers = iter_rows
        .next()
        .ok_or_else(|| PolarsError::NoData("La primera hoja está vacía".into()))?;

    // Convertir cada celda del header a String para usarlo como nombre de columna
    let header_names: Vec<String> = headers
        .iter()
        .map(|cell| match cell {
            Data::String(s) => s.clone(),
            other => format!("{other:?}"), // nombres numéricos u otros
        })
        .collect();

    // --- 3. Rellenar columnas fila por fila ---
    let mut raw_columns: Vec<Vec<Data>> = vec![Vec::new(); header_names.len()];

    for row in iter_rows {
        for (col_idx, cell) in row.iter().enumerate() {
            // Protección por si una fila tiene menos columnas que el header
            if col_idx < raw_columns.len() {
                raw_columns[col_idx].push(cell.clone());
            }
        }
    }

    // --- 4. Inferir tipo y construir ExcelColumn ---
    let excel_columns: Vec<ExcelColumn> = raw_columns
        .into_iter()
        .zip(header_names.iter())
        .map(|(data, name)| {
            // Si la inferencia falla inesperadamente hacemos fallback a String
            let column_type = infer_column_type(&data).unwrap_or(ColumnType::String);
            ExcelColumn {
                name: name.clone(),
                data,
                column_type,
            }
        })
        .collect();

    // --- 5. Convertir cada ExcelColumn a Series de Polars ---
    let series_vec: Vec<Column> = excel_columns
        .iter()
        .map(|ec| column_to_series(ec).into())
        .collect();

    // --- 6. Armar el DataFrame ---
    // En polars 0.55 DataFrame::new requiere (height, columns)
    let height = excel_columns.first().map(|ec| ec.data.len()).unwrap_or(0);
    DataFrame::new(height, series_vec)
}

// ---------------------------------------------------------------------------
// Resultado estructurado del comparador
// ---------------------------------------------------------------------------

/// Información retornada por [`comparador_run`] para que la GUI
/// pueda mostrar advertencias y guardar el CSV.
pub struct ComparadorResult {
    /// Advertencias a mostrar al usuario antes de continuar.
    pub advertencias: Vec<FilaAdvertencia>,
    /// DataFrame con las diferencias encontradas (puede estar vacío).
    pub diferencias: DataFrame,
}

/// Guarda un [`DataFrame`] como CSV en la ruta indicada.
pub fn save_csv(df: &mut DataFrame, csv_path: &str) -> Result<(), PolarsError> {
    use polars::prelude::CsvWriter;
    use polars::prelude::SerWriter;
    use std::fs::File;
    let mut file = File::create(csv_path).map_err(|e| PolarsError::IO {
        error: std::sync::Arc::new(std::io::Error::other(format!(
            "No se pudo crear el archivo CSV '{csv_path}': {e}"
        ))),
        msg: None,
    })?;
    CsvWriter::new(&mut file).finish(df)
}

// ---------------------------------------------------------------------------
// Núcleo del comparador (recibe rutas, retorna resultado estructurado)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoComparacion {
    Flexa,
    Nexxim,
    Bom,
}

fn assign_vacio() -> Expr {
    col("Assign")
        .cast(DataType::String)
        .str()
        .strip_chars(lit(NULL))
        .eq(lit(""))
        .fill_null(lit(true))
}

/// Celdas de la tabla de avisos: Board, referencia, número de parte, X, Y y motivo.
pub type FilaAdvertencia = [String; 6];

fn agregar_aviso(
    filas: &DataFrame,
    motivo: &str,
    advertencias: &mut Vec<FilaAdvertencia>,
) -> Result<(), PolarsError> {
    let columnas = ["Board", "Reference", "Part Number", "Pos X", "Pos Y"];
    for indice in 0..filas.height() {
        let mut fila = std::array::from_fn(|_| String::new());
        fila[5] = motivo.into();
        for (celda, nombre) in fila.iter_mut().zip(columnas) {
            if let Ok(columna) = filas.column(nombre) {
                *celda = match columna.get(indice)? {
                    AnyValue::Null => String::new(),
                    AnyValue::String(valor) => valor.into(),
                    valor => valor.to_string(),
                };
            }
        }
        advertencias.push(fila);
    }
    Ok(())
}

fn advertir_componentes(
    placement: &DataFrame,
    advertencias: &mut Vec<FilaAdvertencia>,
) -> Result<(), PolarsError> {
    for (condicion, motivo) in [
        (col("Skip").eq(lit("Yes")), "Skip = Yes"),
        (assign_vacio(), "Assign vacío"),
    ] {
        let filas = placement.clone().lazy().filter(condicion).collect()?;
        agregar_aviso(&filas, motivo, advertencias)?;
    }
    Ok(())
}

/// Ejecuta la comparación dependiendo del tipo especificado.
/// Retorna un [`ComparadorResult`] con advertencias y el DataFrame de
/// diferencias para que la GUI decida cómo presentarlos.
pub fn comparador_run(
    bom_path: &str,
    target_path: &str,
    tipo: TipoComparacion,
) -> Result<ComparadorResult, PolarsError> {
    preparar_comparacion(bom_path, target_path, tipo)?.comparar()
}

pub struct ComparacionPreparada {
    bom: DataFrame,
    target: DataFrame,
    tipo: TipoComparacion,
    pub advertencias: Vec<FilaAdvertencia>,
}

pub const ENCABEZADOS_REVISION_BOM: [&str; 3] = ["Operation", "Item", "Designators "];

fn preparar_revision_bom(bom: DataFrame) -> Result<DataFrame, PolarsError> {
    // La comparación Python de revisiones usa estas tres claves, sin filtrar Level.
    let bom = bom
        .lazy()
        .select([
            col("Operation").cast(DataType::Float64),
            col("Item").cast(DataType::String).alias("Part Number"),
            col("Designators ")
                .cast(DataType::String)
                .str()
                .extract_all(lit(r"\S+"))
                .alias("Reference"),
        ])
        .filter(
            col("Operation")
                .eq(lit(10.0_f64))
                .or(col("Operation").eq(lit(20.0_f64))),
        )
        .collect()?;
    // Igual que split().explode() de pandas, una referencia vacía conserva la fila.
    bom.explode(
        ["Reference"],
        ExplodeOptions {
            empty_as_null: true,
            keep_nulls: true,
        },
    )
}

fn diferencias_entre_boms(
    anterior: DataFrame,
    reciente: DataFrame,
) -> Result<DataFrame, PolarsError> {
    let claves = || [col("Operation"), col("Part Number"), col("Reference")];
    anterior
        .lazy()
        .with_columns([lit(true).alias("_en_anterior")])
        .join_builder()
        .with(
            reciente
                .lazy()
                .with_columns([lit(true).alias("_en_reciente")]),
        )
        .left_on(claves())
        .right_on(claves())
        .how(JoinType::Full)
        .coalesce(JoinCoalesce::CoalesceColumns)
        .join_nulls(true)
        .finish()
        .filter(
            col("_en_anterior")
                .is_null()
                .or(col("_en_reciente").is_null()),
        )
        .select([
            col("Operation"),
            col("Part Number"),
            col("Reference"),
            when(col("_en_anterior").is_null())
                .then(lit("Solo en BOM reciente"))
                .otherwise(lit("Solo en BOM anterior"))
                .alias("Comparacion"),
        ])
        .sort(
            ["Operation", "Part Number", "Reference", "Comparacion"],
            SortMultipleOptions::default(),
        )
        .collect()
}

/// Lee los archivos y reúne los avisos antes de cruzar sus referencias.
pub fn preparar_comparacion(
    bom_path: &str,
    target_path: &str,
    tipo: TipoComparacion,
) -> Result<ComparacionPreparada, PolarsError> {
    if tipo == TipoComparacion::Bom {
        return Ok(ComparacionPreparada {
            bom: preparar_revision_bom(read_excel(bom_path)?)?,
            target: preparar_revision_bom(read_excel(target_path)?)?,
            tipo,
            advertencias: Vec::new(),
        });
    }

    let mut advertencias = Vec::new();

    // =========================================================================
    // 1. BOM (Syteline)
    // =========================================================================
    let bom_split = read_excel(bom_path)?
        .lazy()
        .rename(["Designators "], ["Reference"], true)
        .rename(["Item"], ["Part Number"], true)
        .select([
            col("Level"),
            col("Operation"),
            col("Part Number"),
            col("Description"),
            col("Reference"),
        ])
        .filter(
            col("Operation")
                .eq(lit(10.0_f64))
                .or(col("Operation").eq(lit(20.0_f64))),
        )
        .filter(col("Level").neq(lit(2.0_f64)))
        .with_columns([col("Reference").str().split(lit(" ")).alias("Reference")])
        .collect()?;

    let bom_exploded = bom_split
        .explode(
            ["Reference"],
            ExplodeOptions {
                empty_as_null: false,
                keep_nulls: false,
            },
        )?
        .lazy()
        .filter(col("Reference").str().len_chars().gt(lit(0u32)))
        .select([
            col("Operation"),
            col("Part Number"),
            col("Description"),
            col("Reference"),
        ])
        .collect()?;

    // =========================================================================
    // 2. TARGET (Flexa, Nexxim, o BOM nuevo)
    // =========================================================================
    let mut target = read_excel(target_path)?;
    target.rename("Ref.", "Reference".into())?;
    let target_df = preparar_placement(target, tipo, &mut advertencias)?;

    Ok(ComparacionPreparada {
        bom: bom_exploded,
        target: target_df,
        tipo,
        advertencias,
    })
}

fn preparar_placement(
    placement: DataFrame,
    tipo: TipoComparacion,
    advertencias: &mut Vec<FilaAdvertencia>,
) -> PolarsResult<DataFrame> {
    // Excluir los marcadores antes de agrupar posiciones o evaluar Skip y Assign.
    let parte = col("Part Number").str().strip_chars(lit(NULL));
    let marcador = if tipo == TipoComparacion::Nexxim {
        // Conservar el filtro histórico de Nexim para el prefijo NOT.
        parte.clone().str().starts_with(lit("NOT"))
    } else {
        lit(false)
    };
    let placement = placement
        .lazy()
        .filter(
            marcador
                .or(parte.str().to_uppercase().eq(lit("NOT IN BOM")))
                .fill_null(lit(false))
                .not(),
        )
        .collect()?;
    let posiciones = [col("Pos X"), col("Pos Y")];
    let repetidas = placement
        .clone()
        .lazy()
        .group_by(posiciones.clone())
        .agg([col("Reference").count().alias("_n")])
        .filter(col("_n").gt(lit(1u32)))
        .select([
            col("Pos X"),
            col("Pos Y"),
            lit(true).alias("Posición repetida"),
        ]);

    let placement = placement
        .lazy()
        .join(
            repetidas,
            posiciones.clone(),
            posiciones,
            JoinArgs::new(JoinType::Left),
        )
        .with_columns([col("Posición repetida").fill_null(lit(false))])
        .collect()?;
    let duplicados = placement
        .clone()
        .lazy()
        .filter(col("Posición repetida"))
        .sort(["Pos X", "Pos Y"], SortMultipleOptions::default())
        .collect()?;
    agregar_aviso(&duplicados, "Posición repetida", advertencias)?;
    advertir_componentes(&placement, advertencias)?;

    placement.select([
        "Board",
        "Part Number",
        "Reference",
        "Skip",
        "Assign",
        "Pos X",
        "Pos Y",
        "Posición repetida",
    ])
}

impl ComparacionPreparada {
    pub fn comparar(self) -> Result<ComparadorResult, PolarsError> {
        let Self {
            bom: bom_exploded,
            target: target_df,
            tipo,
            advertencias,
        } = self;
        // =========================================================================
        // 3. COMPARACIÓN — outer join BOM vs Target
        // =========================================================================
        let diferencias = match tipo {
            TipoComparacion::Flexa | TipoComparacion::Nexxim => bom_exploded
                .lazy()
                .join_builder()
                .with(target_df.lazy())
                .left_on([col("Part Number"), col("Reference")])
                .right_on([col("Part Number"), col("Reference")])
                .how(JoinType::Full)
                .coalesce(JoinCoalesce::CoalesceColumns)
                .finish()
                .with_columns([when(col("Operation").is_null())
                    .then(lit("Solo en Placement"))
                    .when(col("Board").is_null())
                    .then(lit("Solo en BOM"))
                    .otherwise(lit("En ambos archivos"))
                    .alias("Comparacion")])
                .filter(
                    col("Posición repetida")
                        .fill_null(lit(false))
                        .or(col("Skip").eq(lit("Yes")).fill_null(lit(false)))
                        // Un Assign vacío es un aviso solo cuando hay una fila de placement.
                        .or(col("Posición repetida").is_not_null().and(assign_vacio()))
                        .or(col("Comparacion")
                            .neq(lit("En ambos archivos"))
                            .or(col("Skip").is_null())
                            .and(
                                col("Part Number")
                                    .str()
                                    .starts_with(lit("017-"))
                                    .not()
                                    .and(col("Part Number").str().starts_with(lit("051-")).not())
                                    .and(col("Part Number").str().starts_with(lit("140-")).not())
                                    .and(col("Part Number").str().starts_with(lit("124-")).not())
                                    .and(col("Part Number").str().starts_with(lit("Part")).not()),
                            )),
                )
                .select([
                    col("Operation"),
                    col("Board"),
                    col("Reference"),
                    col("Part Number"),
                    col("Skip"),
                    col("Assign"),
                    col("Description"),
                    col("Comparacion"),
                    col("Pos X"),
                    col("Pos Y"),
                    col("Posición repetida"),
                ])
                .collect()?,
            TipoComparacion::Bom => diferencias_entre_boms(bom_exploded, target_df)?,
        };

        Ok(ComparadorResult {
            advertencias,
            diferencias,
        })
    }
}

// ---------------------------------------------------------------------------
// Shim para el binario CLI (core)
// ---------------------------------------------------------------------------

/// Wrapper para la CLI: usa rutas hardcodeadas y muestra el resultado
/// en consola. Para integraciones usa [`comparador_run`] directamente.
pub fn comparador() -> Result<(), PolarsError> {
    let bom_path = "core/src/data/31945-1A-BOM.xlsx";
    let plmt_path = "core/src/data/31495-1A-PLMT.xlsx";

    let result = comparador_run(bom_path, plmt_path, TipoComparacion::Nexxim)?;

    for aviso in &result.advertencias {
        println!("{}", aviso.join(" | "));
    }

    if result.diferencias.height() == 0 {
        println!("No se encontraron diferencias entre BOM y Placement.");
    } else {
        println!("*** RESULTADO FINAL DE LA COMPARACIÓN ***");
        println!("{}", result.diferencias);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conserva_en_el_informe_las_advertencias_de_componentes_que_coinciden() -> PolarsResult<()> {
        let referencias = ["Q6", "Q7", "U2", "U17", "Limpio"];
        let partes = [
            "015-0050-07",
            "015-0012-08",
            "014-23816-00",
            "014-0007-21",
            "014-12345-00",
        ];
        let bom = df!(
            "Reference" => referencias,
            "Part Number" => partes,
            "Operation" => [10; 5],
            "Description" => ["Componente"; 5],
        )?;
        let placement = df!(
            "Reference" => ["Q6", "Q7", "U2", "U17", "Limpio", "Marcador"],
            "Part Number" => [partes[0], partes[1], partes[2], partes[3], partes[4], " not in bom "],
            "Board" => [2; 6],
            "Skip" => ["No", "No", "Yes", "No", "No", "Yes"],
            "Assign" => [Some("A"), Some("A"), Some("A"), None, Some("A"), None],
            "Pos X" => [-63.279, -63.279, -73.039, -54.821, 1.0, 1.0],
            "Pos Y" => [56.642, 56.642, 80.061, 96.647, 1.0, 1.0],
        )?;
        let mut advertencias = Vec::new();
        let target = preparar_placement(placement, TipoComparacion::Flexa, &mut advertencias)?;
        let resultado = ComparacionPreparada {
            bom,
            target,
            tipo: TipoComparacion::Flexa,
            advertencias,
        }
        .comparar()?;

        assert_eq!(resultado.advertencias.len(), 4);
        let informe = resultado
            .diferencias
            .sort(["Reference"], SortMultipleOptions::default())?;
        let refs: Vec<_> = informe
            .column("Reference")?
            .str()?
            .iter()
            .flatten()
            .collect();
        assert_eq!(refs, ["Q6", "Q7", "U17", "U2"]);
        let repetidas: Vec<_> = informe
            .column("Posición repetida")?
            .bool()?
            .iter()
            .flatten()
            .collect();
        assert_eq!(repetidas, [true, true, false, false]);
        assert_eq!(informe.column("Pos X")?.f64()?.get(0), Some(-63.279));
        assert_eq!(informe.column("Pos Y")?.f64()?.get(1), Some(56.642));
        Ok(())
    }

    #[test]
    fn compara_revisiones_por_operacion_parte_y_referencia() -> PolarsResult<()> {
        let anterior = df!(
            "Operation" => [10, 20, 20, 30, 10, 10],
            "Item" => ["P1", "P2", "P3", "IGNORAR-A", "SIN-REF", "RETIRADO"],
            "Designators " => [Some("R1\t R2"), Some("R3"), Some("R4"), Some("R5"), None, None],
            "Level" => [2, 1, 1, 1, 1, 1],
        )?;
        let reciente = df!(
            "Operation" => [10.0, 10.0, 10.0, 30.0, 10.0],
            "Item" => ["P1", "P2", "P4", "IGNORAR-B", "SIN-REF"],
            "Designators " => [Some(" R2  R1 "), Some("R3"), Some("R4"), Some("R5"), Some("  ")],
        )?;
        let diferencias = diferencias_entre_boms(
            preparar_revision_bom(anterior)?,
            preparar_revision_bom(reciente)?,
        )?;
        let operaciones = diferencias.column("Operation")?.f64()?;
        let partes = diferencias.column("Part Number")?.str()?;
        let referencias = diferencias.column("Reference")?.str()?;
        let origen = diferencias.column("Comparacion")?.str()?;
        let filas: Vec<_> = (0..diferencias.height())
            .map(|i| {
                (
                    operaciones.get(i),
                    partes.get(i),
                    referencias.get(i),
                    origen.get(i),
                )
            })
            .collect();
        assert_eq!(
            filas,
            [
                (
                    Some(10.0),
                    Some("P2"),
                    Some("R3"),
                    Some("Solo en BOM reciente")
                ),
                (
                    Some(10.0),
                    Some("P4"),
                    Some("R4"),
                    Some("Solo en BOM reciente")
                ),
                (
                    Some(10.0),
                    Some("RETIRADO"),
                    None,
                    Some("Solo en BOM anterior")
                ),
                (
                    Some(20.0),
                    Some("P2"),
                    Some("R3"),
                    Some("Solo en BOM anterior")
                ),
                (
                    Some(20.0),
                    Some("P3"),
                    Some("R4"),
                    Some("Solo en BOM anterior")
                ),
            ]
        );
        Ok(())
    }

    #[test]
    fn dos_revisiones_identicas_no_generan_diferencias() -> PolarsResult<()> {
        let fixture =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/data/31179-1D-BOM.xlsx");
        let ruta = fixture.to_str().unwrap();
        let resultado = comparador_run(ruta, ruta, TipoComparacion::Bom)?;
        assert!(resultado.advertencias.is_empty());
        assert_eq!(resultado.diferencias.height(), 0);
        Ok(())
    }
}
