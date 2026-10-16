use calamine::{Data, Reader, Xlsx, open_workbook};
use chrono::prelude::*;
use polars::prelude::*;

// ---------------------------------------------------------------------------
// Tipos internos para la inferencia de columnas--------------------bool_int: bool,
#[derive(Debug)]
enum ColumnType {
    Float,
    Int,
    String,
}
#[derive(Debug)]
enum InferError {
    UnsupportedType,
}

struct ExcelColumn {
    name: String,
    data: Vec<Data>,
    column_type: ColumnType,
}

fn match_type(
    bool_int: &bool,
    bool_float: &bool,
    bool_string: &bool,
) -> Result<ColumnType, InferError> {
    match (bool_int, bool_float, bool_string) {
        (false, false, false) => Ok(ColumnType::String),
        (true, false, false) => Ok(ColumnType::Int),
        (false, true, false) => Ok(ColumnType::Float),
        (true, true, false) => Ok(ColumnType::Float),
        (false, false, true) => Ok(ColumnType::String),
        (true, false, true) => Err(InferError::UnsupportedType),
        (false, true, true) => Err(InferError::UnsupportedType),
        (true, true, true) => Err(InferError::UnsupportedType),
        _ => Err(InferError::UnsupportedType),
    }
}

fn infer_column_type(column: &[Data]) -> Result<ColumnType, InferError> {
    let mut has_int = false;
    let mut has_float = false;
    let mut has_string = false;
    for cell in column {
        match cell {
            Data::Empty => {
                continue;
            }

            Data::Float(_) => {
                has_float = true;
                //return Ok(ColumnType::Float);
            }

            Data::String(_) => {
                has_string = true;
                //return Ok(ColumnType::String);
            }

            Data::Int(_) => {
                has_int = true;
                //return Ok(ColumnType::Int);
            }
            // fechas,o algun dato no contemplado en las celdas
            _ => return Err(InferError::UnsupportedType),
        }
    }

    // en este punto significa que todos nuestros filtros se acabaron,es decir las celdas de la columna son `Empty`.
    // podriamos decidir tratar la columna como String (el mejor de los casos)
    // o devolver un error. la trataremos como string para no perder la relacion de las columnas y las filas
    match_type(&has_int, &has_float, &has_string)
}

pub fn read_excel(path: &str) {
    let mut workbook: Xlsx<_> = open_workbook(path).expect("No fue posible abrir el archivo XLSX");

    let range = workbook
        .worksheet_range_at(0)
        .expect("No se encontró ninguna hoja")
        .expect("No se pudo leer la hoja");

    let mut iter_rows = range.rows();

    let headers = iter_rows.next().expect("La hoja no contiene headers");

    let mut columns: Vec<Vec<Data>> = vec![Vec::new(); headers.len()];

    for row in iter_rows {
        for (column_index, cell) in row.iter().enumerate() {
            columns[column_index].push(cell.clone());
        }
    }

    //println!("Headers: {headers:#?}");
    //println!("Columns: {columns:#?}");
    for (index, column) in columns.iter().enumerate() {
        println!(
            "Columna {} ({:?}) → {:?}",
            index,
            headers[index],
            infer_column_type(column)
        );
    }
}

/*
pub fn read_excel(path: &str) {
    // cargamos el archivo xlsx con calamine
    let mut workbook: Xlsx<_> = open_workbook(path).expect("No fue posible abrir el archivo XLSX");
    // leemos la primera hoja y definimos el rango
    let range = workbook
        .worksheet_range_at(0)
        .expect("No se encontro ninguna hoja")
        .expect("No se pudo leer la hoja");
    // ---------------- DEBUG -------------------
    //println!("Range: {:?}", range); // retorna la lectura de todas las celdas
    // for row in range.rows() {
    //     println!("{:?}", row); // retorna la lectura de cada fila
    // }

    // // imprimir cada fila con sus valores de celda
    // for row in range.rows() {
    //     for cell in row {
    //         println!("{:?}", cell);
    //     }
    //     println!("------")
    // }
    // -------------------------------------

    let mut iter_rows = range.rows();
    let headers = iter_rows.next().unwrap();
    let mut columns: Vec<Vec<Data>> = vec![Vec::new(); headers.len()];

    //println!("Headers: {:?}", headers); // extraemos los encabezados normalmente la primera fila
    //println!("Columns: {:?}", columns); // definimos el rango de las columnas es decir donde cargaremos los datos de las celdas
    for row in iter_rows {
        for (column_index, cell) in row.iter().enumerate() {
            columns[column_index].push(cell.clone());
            // DEBUG
            //println!("Columna: {column_index}: {cell:?}");
            //obtenemos algo como :
            /*
                Columna: 0: Float(1.0)
                Columna: 1: String("C106")
                Columna: 2: Float(-35.897)
                Columna: 3: Float(64.297)
                Columna: 4: Float(0.0)
                Columna: 5: String("106-0670-02")
                Columna: 6: Empty
                Columna: 7: String("Yes")
                Columna: 8: String("Yes")
                Columna: 9: String("FID1-1")
                Columna: 10: String("FID4-3")
                Columna: 11: Empty
                Columna: 12: Empty
                Columna: 13: Empty
                Columna: 14: String("No")
                Columna: 15: String("Arc")
                Columna: 16: String("CP64321")
                Columna: 0: Float(1.0)
                Columna: 1: String("C109")
                Columna: 2: Float(-82.116)
            */
        }
    }
    //println!("Headers: {:#?}", headers);
    //println!("Columns: {:#?}", columns);
    //println!("Primera columna: {:?}", columns[0]);

    // ---------------------------------------------------------
    // DEBUG ( Vector a series)
    // let mut board: Vec<f64> = Vec::new();
    // for cell in &columns[0] {
    //     match cell {
    //         Data::Float(value) => {
    //             board.push(*value);
    //         }
    //         _ => {
    //             println!("Valor inesperado!");
    //         }
    //     }
    // }
    // println!("Board: {:?}", board);
    // // crear seria a partir de vector
    // let board_series = Series::new("Board".into(), board);
    // println!("Board Series: {:?}", board_series);

    // let mut references: Vec<String> = Vec::new();

    // for cell in &columns[1] {
    //     match cell {
    //         Data::String(value) => {
    //             references.push(value.clone());
    //         }
    //         _ => {
    //             println!("Valor inesperado!");
    //         }
    //     }
    // }
    // println!("References: {:?}", references);
    // let references_series = Series::new("References".into(), references);
    // println!("References Series: {:?}", references_series);

    // // Caso de dos valores (String - Empty)
    // let mut assign: Vec<Option<String>> = Vec::new();

    // for cell in &columns[16] {
    //     match cell {
    //         Data::String(value) => {
    //             assign.push(Some(value.clone()));
    //         }
    //         Data::Empty => {
    //             assign.push(None);
    //         }
    //         _ => {
    //             println!("Valor inesperado!");
    //         }
    //     }
    // }
    // println!("Assing: {:?}", assign);
    // let assing_series = Series::new("Assing".into(), assign);
    // println!("Asiing Series: {:?}", assing_series);

    // // Caso de valor Empty
    // let mut place_before: Vec<Option<String>> = Vec::new();

    // for cell in &columns[6] {
    //     match cell {
    //         Data::String(value) => {
    //             place_before.push(Some(value.clone()));
    //         }
    //         Data::Empty => {
    //             place_before.push(None);
    //         }
    //         _ => {
    //             println!("Valor inesperado!");
    //         }
    //     }
    // }
    // println!("Place Before: {:?}", place_before);
    // let place_before_series = Series::new("Place Before".into(), place_before);
    // println!("Place Before Series: {:?}", place_before_series);
    // ----------------------------------------------------
    // probar la inferencia de tipo
    println!("Columna 0: {:?}", infer_column_type(&columns[0])); // inferir tipo de la columna 0
    println!("Columna 1: {:?}", infer_column_type(&columns[1])); // inferir tipo de la columna 1
    println!("Columna 16: {:?}", infer_column_type(&columns[16])); // inferir tipo de la columna 16
}
*/

pub fn intro() -> Result<(), PolarsError> {
    // Ejemplo de un dataframe basico con nombres,fechas de cumpleaños,peso y altura
    let mut df: DataFrame = df!(
        "name" => ["Alice Archer", "Ben Brown", "Chloe Cooper", "Daniel Donovan"],
        "birthdate" => [
            NaiveDate::from_ymd_opt(1997, 1, 10).unwrap(),
            NaiveDate::from_ymd_opt(1985, 2, 15).unwrap(),
            NaiveDate::from_ymd_opt(1983, 3, 22).unwrap(),
            NaiveDate::from_ymd_opt(1981, 4, 30).unwrap(),
        ],
        "weight" => [57.9, 72.5, 53.6, 83.1],  // (kg)
        "height" => [1.56, 1.77, 1.65, 1.75],  // (m)
    )
    .unwrap();
    println!("Personal: {df}");

    // Lectura de un archivo csv
    let data = LazyCsvReader::new(PlRefPath::new("core/src/data/personal.csv"))
        .with_has_header(true)
        .finish()?; /* hasta este punto es una lectura completa de un csv */

    println!("Data csv:{}", data.collect()?);

    // select
    // podemos clonarlo para manipularlo o simplemente modificar el original
    let result_select = df
        .clone() // clonamos
        .lazy() // tipo lazy
        .select([
            // seleccionamos las columnas e incluso unificamos dos como bmi
            col("name"),
            col("weight") / col("height").pow(2).alias("bmi"),
        ])
        .collect()?;
    println!("Dataframe con '.select': {}", result_select); //el resultado es un dataframe a base de otro

    // with columns
    // similar con with_columns() pero este retorna el dataframe original mas las columnas modificadas
    let result_with_columns = df
        .clone()
        .lazy()
        .with_columns([col("weight") / col("height").pow(2).alias("bmi")])
        .collect()?;
    println!("Dataframe con '.with_columns': {}", result_with_columns);

    // filter
    // filter crea un segundo dataframe con un subconjunto de las filas del original
    let result_filter = df
        .clone()
        .lazy()
        //.filter(col("birthdate").dt().year().lt(lit(1990))) // ejemplo de filtro sencillo
        .filter(
            col("birthdate")
                .is_between(
                    // definimos un rango de fechas ( fecha inicio / fecha fin )
                    lit(NaiveDate::from_ymd_opt(1982, 12, 31).unwrap()),
                    lit(NaiveDate::from_ymd_opt(1990, 12, 31).unwrap()),
                    ClosedInterval::Both,
                )
                .and(col("height").gt(lit(1.7))), // agregamos otra condicion, de peso > 1.7
        )
        .collect()?;
    println!("Dataframe con '.filter': {}", result_filter);

    // probar funcionamiento de funcion propia
    let mut df_excel = read_excel(
        "/home/Echxvx/development/programmer/Proyectos/comprensive_rust/RustComp/core/src/data/28231-1E_PLMT.xlsx",
    );
    Ok(())
}
