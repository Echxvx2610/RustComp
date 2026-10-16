// importar bom_check desde la librería core_lib
use core_lib::bom_check::comparador;
//use core_lib::intro_polars::intro;

fn main() {
    // if let Err(e) = comparador() {
    //     eprintln!("Error al ejecutar el comparador: {}", e);
    // }
    if let Err(e) = comparador() {
        eprintln!("Error al ejecutar la intro: {}", e);
    }
}
