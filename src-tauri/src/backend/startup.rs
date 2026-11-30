//! Lets commands wait for the backend, which is initialized in the background.

use super::Backend;
use std::sync::{Arc, Condvar, Mutex};

#[derive(Default)]
pub struct BackendStartup {
    result: Mutex<Option<Result<Arc<Backend>, String>>>,
    ready: Condvar,
}

impl BackendStartup {
    pub fn finish(&self, result: Result<Backend, String>) {
        match self.result.lock() {
            Ok(mut state) => {
                *state = Some(result.map(Arc::new));
                self.ready.notify_all();
            }
            Err(_) => eprintln!("无法保存后端初始化结果。"),
        }
    }

    pub fn wait(&self) -> Result<Arc<Backend>, String> {
        let state = self
            .result
            .lock()
            .map_err(|_| "后端初始化状态不可用。".to_string())?;
        let state = self
            .ready
            .wait_while(state, |result| result.is_none())
            .map_err(|_| "后端初始化状态不可用。".to_string())?;
        state.as_ref().expect("initialization completed").clone()
    }

    /// The backend, if initialization has already succeeded.
    pub fn initialized(&self) -> Option<Arc<Backend>> {
        self.result.lock().ok().and_then(|result| {
            result
                .as_ref()
                .and_then(|result| result.as_ref().ok())
                .cloned()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_startup_wakes_waiters_and_reports_initialization_failure() {
        let startup = Arc::new(BackendStartup::default());
        let waiter = Arc::clone(&startup);
        let thread = std::thread::spawn(move || waiter.wait().err());
        startup.finish(Err("初始化失败".into()));
        assert_eq!(thread.join().unwrap().as_deref(), Some("初始化失败"));
        assert_eq!(startup.wait().err().as_deref(), Some("初始化失败"));
    }
}
