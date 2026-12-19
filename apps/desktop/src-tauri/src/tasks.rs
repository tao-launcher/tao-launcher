use tauri::AppHandle;

/// Run filesystem, SQLite and native blocking calls outside the async executor.
pub async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(|error| format!("后台任务异常终止：{error}"))?
}

/// Called from a blocking worker, without any locks needed by AppKit.
pub fn on_main<T: Send + 'static>(
    app: &AppHandle,
    job: impl FnOnce(&AppHandle) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (send, receive) = std::sync::mpsc::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let _ = send.send(job(&handle));
    })
    .map_err(|error| error.to_string())?;
    receive.recv().map_err(|_| "主线程任务中断".to_owned())?
}
