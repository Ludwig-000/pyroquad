use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use crate::engine::PChannel::PChannel;
use crate::engine::PError::PError;

use crate::engine::PThreading::thread_pool;
use crate::py_abstractions::Loading::FileData::FileData;
use crate::py_abstractions::PFuture::{FileDataFuture};

pub static PC_ASSET_FOLDER: LazyLock<Mutex<String>> = 
    LazyLock::new(|| Mutex::new(String::new()));

/// Resolves `rel_path` relative to `folder`, rejecting path traversal and
/// symlink escapes whenever `folder` is non-empty.
fn resolve_asset_path_in(folder: &str, path: &str, for_write: bool) -> Result<PathBuf, String> {
    if path.contains('\0') {
        return Err("Asset path must not contain null bytes".to_string());
    }

    if folder.is_empty() {
        return Ok(PathBuf::from(path));
    }

    let mut clean_rel = PathBuf::new();
    for component in Path::new(path).components() {
        match component {
            Component::Normal(part) => clean_rel.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!(
                    "Invalid asset path '{path}': path must stay within the configured asset folder"
                ));
            }
        }
    }

    if clean_rel.as_os_str().is_empty() {
        return Err("Asset path must not be empty".to_string());
    }

    let base = PathBuf::from(folder);
    let joined = base.join(&clean_rel);

    if let Ok(canon_base) = std::fs::canonicalize(&base) {
        if for_write {
            let mut ancestor = joined.as_path();
            while !ancestor.exists() {
                match ancestor.parent() {
                    Some(p) if !p.as_os_str().is_empty() => ancestor = p,
                    _ => break,
                }
            }
            if ancestor.exists() {
                let canon_ancestor = std::fs::canonicalize(ancestor)
                    .map_err(|e| format!("Failed to resolve asset path '{path}': {e}"))?;
                if !canon_ancestor.starts_with(&canon_base) {
                    return Err(format!(
                        "Invalid asset path '{path}': resolved path escapes the configured asset folder"
                    ));
                }
            }
            if let Ok(meta) = std::fs::symlink_metadata(&joined) {
                if meta.file_type().is_symlink() {
                    let canon_target = std::fs::canonicalize(&joined).map_err(|_| {
                        format!(
                            "Invalid asset path '{path}': refusing to write through broken symlink"
                        )
                    })?;
                    if !canon_target.starts_with(&canon_base) {
                        return Err(format!(
                            "Invalid asset path '{path}': symlink target escapes the configured asset folder"
                        ));
                    }
                }
            }
        } else if joined.exists() || std::fs::symlink_metadata(&joined).is_ok() {
            let canon_target = std::fs::canonicalize(&joined)
                .map_err(|e| format!("Failed to resolve asset path '{path}': {e}"))?;
            if !canon_target.starts_with(&canon_base) {
                return Err(format!(
                    "Invalid asset path '{path}': symlink target escapes the configured asset folder"
                ));
            }
        }
    }

    Ok(joined)
}

pub(crate) fn resolve_asset_path(path: &str, for_write: bool) -> PyResult<PathBuf> {
    let folder = PC_ASSET_FOLDER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    resolve_asset_path_in(&folder, path, for_write).map_err(PyValueError::new_err)
}

pub(crate) fn validate_asset_path(path: &str, for_write: bool) -> PyResult<()> {
    let _ = resolve_asset_path(path, for_write)?;
    Ok(())
}

/// Loads a file.
#[pyfunction]
pub fn load_file(path: &str)-> PyResult<FileData>{
    let resolved = resolve_asset_path(path, false)?;

    match std::fs::read(&resolved) {
        Ok(bytes) => Ok(
            FileData { bytes }
        ),
        Err(e) => {
            Err(PError::BasicErr(
                format!("Failed to load file {}: {}", resolved.display(), e)
            ).into())
        }
    }
}


#[pyfunction]
pub fn load_file_future(path: &str) -> PyResult<Py<FileDataFuture>> {
    let (tx, rx) = PChannel::channel();
    let path_str = path.to_string();

    thread_pool(crate::engine::PThreading::TaskType::LOAD, move || {
        let result = load_file(&path_str);
        let _ = tx.send(result);
    });

    FileDataFuture::new(rx)

}

#[cfg(not(target_os = "emscripten"))]
/// Downloads a file and returning it's raw data.
#[pyfunction]
pub fn download_file(url: &str) -> PyResult<FileData> {

    
    use std::thread;
    use std::time::Duration;
    use reqwest::blocking::Client;
    use pyo3::prelude::*;
    static CLIENT: LazyLock<Client> = LazyLock::new(|| {
        Client::builder()
            .user_agent("PyroquadEngine")
            .pool_max_idle_per_host(32)
            .build()
            .expect("Failed to initialize HTTP client")
    });


    let max_retries = 7;
    let mut retry_delay = Duration::from_millis(100);

    for attempt in 1..=max_retries {
        let request = CLIENT.get(url).send();

        match request.and_then(|r| r.error_for_status()).and_then(|r| r.bytes()) {
            Ok(bytes) => return Ok(FileData { bytes: bytes.to_vec() }),
            Err(err) => {
                if attempt == max_retries {
                    return Err(PError::BasicErr(format!("Failed to download {url}: {err}")).into());
                }
                thread::sleep(retry_delay);
                retry_delay *= 2;
            }
        }
    }
    
    Err(PError::BasicErr(format!("Download timed out for {url}")).into())
}

/// Downloads a file and returns its raw data.
///
/// In the browser this is a real `fetch`, waited on by suspending the Python
/// stack through JSPI rather than by blocking the thread - blocking would stop
/// the event loop that has to deliver the response in the first place.
/// Prefer `download_file_future()` when loading more than one thing: it lets
/// the downloads overlap.
#[cfg(target_os = "emscripten")]
#[pyfunction]
pub fn download_file(url: &str) -> PyResult<FileData> {
    match crate::web::fetch_blocking(url) {
        Ok(bytes) => Ok(FileData { bytes }),
        Err(e) => Err(PError::BasicErr(e).into()),
    }
}

#[cfg(not(target_os = "emscripten"))]
#[pyfunction]
pub fn download_file_future(url: &str) -> PyResult<Py<FileDataFuture>> {
    let (tx, rx) = PChannel::channel();
    let url = url.to_string();

    thread_pool(crate::engine::PThreading::TaskType::DOWNLOAD ,move || {
        let result: PyResult<FileData> = download_file(&url);
        let _ = tx.send(result); 
    });

    FileDataFuture::new(rx)
}

/// Browser build: no thread to hand the download to, but also none needed -
/// the fetch is already asynchronous, so this just hands back the future and
/// lets the callback fill it in. Downloads started this way run concurrently.
#[cfg(target_os = "emscripten")]
#[pyfunction]
pub fn download_file_future(url: &str) -> PyResult<Py<FileDataFuture>> {
    let (tx, rx) = PChannel::channel();

    crate::web::fetch(url, move |result| {
        let _ = tx.send(match result {
            Ok(bytes) => Ok(FileData { bytes }),
            Err(e) => Err(PError::BasicErr(e).into()),
        });
    });

    FileDataFuture::new(rx)
}


/// Writes raw data to file.
/// On the web this lands in Emscripten's in-memory filesystem (MEMFS).
#[pyfunction]
pub fn write_to_file(contents: &FileData, path: String) -> PyResult<()> {
    let resolved = resolve_asset_path(&path, true)?;

    // ensure the asset folder exists.
    if let Some(parent) = resolved.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                PError::BasicErr(format!("Failed to create directory {:?}: {}", parent, e))
            })?;
        }
    }

    let folder = PC_ASSET_FOLDER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if !folder.is_empty() {
        if let (Ok(canon_base), Some(parent)) = (std::fs::canonicalize(&folder), resolved.parent()) {
            let canon_parent = std::fs::canonicalize(parent).map_err(|e| {
                PError::BasicErr(format!("Failed to resolve directory {:?}: {}", parent, e))
            })?;
            if !canon_parent.starts_with(&canon_base) {
                return Err(PyValueError::new_err(format!(
                    "Invalid asset path '{path}': resolved directory escapes the configured asset folder"
                )));
            }
        }
    }

    std::fs::write(&resolved, &contents.bytes).map_err(|e| {
        PError::BasicErr(format!("Failed to write to file {}: {e}", resolved.display()))
    })?;
    Ok(())
}

pub fn does_file_exist(path: &str) -> bool {
    match resolve_asset_path(path, false) {
        Ok(resolved) => resolved.exists(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::resolve_asset_path_in;
    use std::path::PathBuf;

    #[test]
    fn allows_nested_relative_paths_within_asset_folder() {
        let resolved = resolve_asset_path_in("assets/TwoDGame", "sprites/hero.png", false).unwrap();
        assert_eq!(resolved, PathBuf::from("assets/TwoDGame").join("sprites").join("hero.png"));

        let cur = resolve_asset_path_in("assets/TwoDGame", "./sprites/./hero.png", true).unwrap();
        assert_eq!(cur, PathBuf::from("assets/TwoDGame").join("sprites").join("hero.png"));
    }

    #[test]
    fn rejects_traversal_and_absolute_paths_when_asset_folder_set() {
        assert!(resolve_asset_path_in("assets", "../secret.txt", false).is_err());
        assert!(resolve_asset_path_in("assets", "sub/../../secret.txt", true).is_err());
        assert!(resolve_asset_path_in("assets", "/etc/passwd", false).is_err());
        assert!(resolve_asset_path_in("assets", "", false).is_err());
        assert!(resolve_asset_path_in("assets", ".", false).is_err());
        assert!(resolve_asset_path_in("assets", "foo\0bar.png", false).is_err());
        #[cfg(windows)]
        {
            assert!(resolve_asset_path_in("assets", r"C:\Windows\win.ini", false).is_err());
            assert!(resolve_asset_path_in("assets", r"..\secret.txt", true).is_err());
        }
    }

    #[test]
    fn empty_asset_folder_keeps_direct_paths() {
        let resolved = resolve_asset_path_in("", "example_image.jpg", false).unwrap();
        assert_eq!(resolved, PathBuf::from("example_image.jpg"));
        assert!(resolve_asset_path_in("", "bad\0path", false).is_err());
    }
}