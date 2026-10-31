// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//
// `oaRustCore.csv_parser` — the Python edge's door to THE CSV parser.
//
// Owns: turning `data_migration::csv_importer::parse_and_classify_csv` (the
// file in DATATYPE.wireless.CSV/SRC/csv_importer.rs) into the
// `(headers, rows)` pair `IMPORT.file.CSV` hands back to Python.
//
// Must not: parse. Until LOOSE-datatype-wireless-csv-the-python-edge this file
// was a second CSV parser with its own header aliases, so the same file gave
// one set of records through the Python edge and another through the worker,
// the orchestrator and the runner. Every caller now runs `classify_csv_str`.
//
// A file that yields no record is an error here, never an empty list: a caller
// of `convert_csv_unknown` cannot see `status`, and an empty result reads as an
// imported, empty show (IMPORT.file.CSV/Tests/test_negative_paths.py).

use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

use crate::data_migration::csv_importer::{parse_and_classify_csv, StandardRfRecord};

/// The columns of each row, in order. `BAND` is the vendor's band (only the
/// Soundbase export carries one; empty otherwise).
const HEADERS: [&str; 6] = ["ZONE", "GROUP", "DEVICE", "NAME", "FREQ_MHZ", "BAND"];

fn io_error(message: String) -> PyErr {
    PyErr::new::<pyo3::exceptions::PyIOError, _>(message)
}

fn row<'py>(py: Python<'py>, record: &StandardRfRecord) -> PyResult<Bound<'py, PyDict>> {
    let row = PyDict::new_bound(py);
    row.set_item("ZONE", &record.zone)?;
    row.set_item("GROUP", &record.group)?;
    row.set_item("DEVICE", &record.device)?;
    row.set_item("NAME", &record.channel_name)?;
    row.set_item("FREQ_MHZ", record.frequency_mhz)?;
    row.set_item("BAND", &record.band)?;
    Ok(row)
}

#[pyfunction]
/// `(headers, rows)` for the CSV at `file_path`; OSError when it cannot be
/// read or yields no record.
fn convert_csv_unknown(py: Python<'_>, file_path: String) -> PyResult<(Vec<String>, Py<PyList>)> {
    let result = parse_and_classify_csv(&file_path).map_err(io_error)?;
    if result.records.is_empty() {
        return Err(io_error(format!(
            "{}: no record found ({}, {} row(s) skipped)",
            file_path, result.pattern_name, result.skipped_rows
        )));
    }
    let rows = PyList::empty_bound(py);
    for record in &result.records {
        rows.append(row(py, record)?)?;
    }
    Ok((HEADERS.iter().map(|h| h.to_string()).collect(), rows.unbind()))
}

#[pymodule]
pub fn apkaudio_csvparser_rs(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(convert_csv_unknown, m)?)?;
    Ok(())
}
