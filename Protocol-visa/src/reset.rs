// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
use pyo3::prelude::*;
use crate::pyvisa_wrapper::execute_write;

#[pyfunction]
// Inline comment: Logic for reset
pub fn reset(py: Python<'_>, resource_name: &str) -> PyResult<()> {
    execute_write(py, resource_name, "*RST")
}
