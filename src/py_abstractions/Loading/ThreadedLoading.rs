use pyo3::prelude::*;
 

use pyo3::types::PyDict;
use pyo3::PyResult;

use std::thread;
use crate::engine::PChannel::PChannel;
use crate::py_abstractions::Loading::FileData::FileData;
use crate::py_abstractions::Loading::Loading::{self as load, download_file, load_file, write_to_file};
use crate::py_abstractions::PFuture::{EmptyFuture, FileDataFuture};



/// Namespace for static Download-related functions.
#[pyclass]
pub struct Loading;


#[cfg(target_os = "emscripten")]
#[pymethods]
impl Loading {
    /// Browser build of `download_file_and_save_future` above.
    ///
    /// Same contract, without the thread pool: the fetch is asynchronous to
    /// begin with, so the future is handed back immediately and its callback
    /// fills it in. `write_to_file` lands in Emscripten's in-memory filesystem,
    /// which `load_file` reads back exactly as it would on desktop - so the
    /// download-then-read-then-decode pipeline the example game uses needs no
    /// changes at all.
    #[staticmethod]
    #[pyo3(signature = (url, filepath, skip_existing=true))]
    pub fn download_file_and_save_future(url: String, filepath: String, skip_existing: bool) -> PyResult<Py<EmptyFuture>> {
        use crate::py_abstractions::Loading::Loading::{does_file_exist, validate_asset_path};

        validate_asset_path(&filepath, true)?;

        let (tx, rx) = PChannel::channel();

        if skip_existing && does_file_exist(&filepath) {
            let _ = tx.send(Ok(()));
            return EmptyFuture::new(rx);
        }

        crate::web::fetch(&url, move |result| {
            let outcome = match result {
                Ok(bytes) => write_to_file(&FileData { bytes }, filepath.clone()),
                Err(e) => Err(crate::engine::PError::PError::BasicErr(e).into()),
            };
            let _ = tx.send(outcome);
        });

        EmptyFuture::new(rx)
    }

    #[staticmethod]
    fn download_file_future(url: &str) -> PyResult<Py<FileDataFuture>> {
        load::download_file_future(url)
    }
}

#[cfg(not(target_os = "emscripten"))]
#[pymethods]
impl Loading {
    
    

    
    /// downloads a ressource file and saves it at the given filepath.
    /// If `skip_existing` is true (the default), does nothing when the given
    /// filepath already exists; otherwise the file is downloaded and overwritten.
    #[staticmethod]
    #[pyo3(signature = (url, filepath, skip_existing=true))]
    pub fn download_file_and_save(url: String, filepath: String, skip_existing: bool) -> PyResult<()> {
        use crate::py_abstractions::Loading::Loading::{does_file_exist, validate_asset_path};

        validate_asset_path(&filepath, true)?;

        if skip_existing && does_file_exist(&filepath) {
            return Ok(());
        }

        let data = download_file(&url)?;
        write_to_file(&data, filepath)
    }

    /// downloads a ressource file and saves it at the given filepath.
    /// If `skip_existing` is true (the default), does nothing when the given
    /// filepath already exists; otherwise the file is downloaded and overwritten.
    #[cfg(not(target_os = "emscripten"))]
    #[staticmethod]
    #[pyo3(signature = (url, filepath, skip_existing=true))]
    pub fn download_file_and_save_future(url: String, filepath: String, skip_existing: bool) -> PyResult<Py<EmptyFuture>> {
        use crate::{engine::{PChannel::PChannel, PThreading::{limited_thread, thread_pool}}, py_abstractions::Loading::Loading::{does_file_exist, validate_asset_path}};

        validate_asset_path(&filepath, true)?;

        let (tx, rx) = PChannel::channel();

        thread_pool(crate::engine::PThreading::TaskType::DOWNLOAD, move || {
            let result = (|| -> PyResult<()> {
                if !(skip_existing && does_file_exist(&filepath)) {
                    let data = download_file(&url)?;
                    write_to_file(&data, filepath)?;
                }
                Ok(())
            })();
            let _ = tx.send(result);
        });

        EmptyFuture::new(rx)
    }


    /// downloads a ressource file, saves it at the given filepath and returns its data.
    /// If `skip_existing` is true (the default) and the filepath already exists,
    /// the existing file is loaded instead of downloading it again.
    #[staticmethod]
    #[pyo3(signature = (url, filepath, skip_existing=true))]
    pub fn download_file_and_save_and_load(url: String, filepath: String, skip_existing: bool)-> PyResult<FileData>{
        use crate::py_abstractions::Loading::Loading::{does_file_exist, validate_asset_path};

        validate_asset_path(&filepath, true)?;

        if skip_existing && does_file_exist(&filepath) {
            return load_file(&filepath);
        }

        let data = download_file(&url)?;
        write_to_file(&data, filepath)?;
        Ok(data)
    }

    
    #[staticmethod]
    fn download_file(url: &str) -> PyResult<FileData> {
        load::download_file(url)
    }

    #[cfg(not(target_os = "emscripten"))]
    #[staticmethod]
    fn download_file_future(url: &str) -> PyResult<Py<FileDataFuture>> {
        use crate::{engine::{PChannel::PChannel, PThreading::{limited_thread, thread_pool}}, py_abstractions::Loading::Loading::does_file_exist};
        let (tx, rx) = PChannel::channel();

        let url = url.to_string();
        thread_pool(crate::engine::PThreading::TaskType::DOWNLOAD, move || {
            let res = download_file(&url);
            let _ = tx.send(res);
        });

        FileDataFuture::new(rx)
    }





}