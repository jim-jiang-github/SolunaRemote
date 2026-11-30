//! Shared application state and its lifecycle.

mod snapshot;
mod startup;

pub use startup::BackendStartup;

use crate::{
    access::{AccessServer, AccessState},
    client::ClientRuntime,
    events::{self, Events},
    host_control::HostControl,
    host_runtime::HostRuntime,
    network::ValueStatus,
    platform::paths,
    store::Store,
};
use serde_json::Value;
#[cfg(target_os = "macos")]
use std::sync::atomic::AtomicBool;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

pub struct Backend {
    store: Mutex<Store>,
    access: Mutex<AccessState>,
    access_server: Mutex<Option<AccessServer>>,
    discovery: Mutex<Option<mdns_sd::ServiceDaemon>>,
    statuses: Mutex<HashMap<String, ValueStatus>>,
    host_operation: Mutex<()>,
    pub host: Arc<Mutex<HostRuntime>>,
    pub control: Arc<Mutex<HostControl>>,
    pub client: Arc<Mutex<ClientRuntime>>,
    #[cfg(target_os = "macos")]
    pub watching_accessibility: AtomicBool,
    pub resources: PathBuf,
    pub events: Events,
}

fn lock<'a, T>(mutex: &'a Mutex<T>, unavailable: &str) -> Result<MutexGuard<'a, T>, String> {
    mutex.lock().map_err(|_| unavailable.to_string())
}

pub fn lock_host(host: &Mutex<HostRuntime>) -> Result<MutexGuard<'_, HostRuntime>, String> {
    lock(host, "Sunshine 主机状态不可用。")
}

pub fn lock_client(client: &Mutex<ClientRuntime>) -> Result<MutexGuard<'_, ClientRuntime>, String> {
    lock(client, "客户端串流状态不可用。")
}

impl Backend {
    pub fn initialize(app: &tauri::AppHandle) -> Result<Self, String> {
        let user_data = paths::user_data_dir()?;
        std::fs::create_dir_all(&user_data).map_err(|error| error.to_string())?;
        let store = Store::open(&user_data)?;
        let access = AccessState::open(&user_data.join("access"))?;
        let resources = paths::bundled_resources(app)?;
        let host = create_host(&resources, &user_data)?;
        Ok(Self {
            store: Mutex::new(store),
            access: Mutex::new(access),
            access_server: Mutex::new(None),
            discovery: Mutex::new(None),
            statuses: Mutex::new(HashMap::new()),
            host_operation: Mutex::new(()),
            host: Arc::new(Mutex::new(host)),
            control: Arc::new(Mutex::new(HostControl::new(user_data.join("identity")))),
            client: Arc::new(Mutex::new(ClientRuntime::new())),
            #[cfg(target_os = "macos")]
            watching_accessibility: AtomicBool::new(false),
            resources,
            events: Arc::new(events::TauriEvents(app.clone())),
        })
    }

    pub fn store(&self) -> Result<MutexGuard<'_, Store>, String> {
        lock(&self.store, "本地设备数据不可用。")
    }

    pub fn statuses(&self) -> Result<MutexGuard<'_, HashMap<String, ValueStatus>>, String> {
        lock(&self.statuses, "设备状态不可用。")
    }

    pub fn access(&self) -> Result<MutexGuard<'_, AccessState>, String> {
        lock(&self.access, "本机访问配置不可用。")
    }

    pub fn access_server(&self) -> Result<MutexGuard<'_, Option<AccessServer>>, String> {
        lock(&self.access_server, "访问服务状态不可用。")
    }

    pub fn discovery(&self) -> Result<MutexGuard<'_, Option<mdns_sd::ServiceDaemon>>, String> {
        lock(&self.discovery, "设备发现状态不可用。")
    }

    pub fn host(&self) -> Result<MutexGuard<'_, HostRuntime>, String> {
        lock_host(&self.host)
    }

    pub fn control(&self) -> Result<MutexGuard<'_, HostControl>, String> {
        lock(&self.control, "客户端配对状态不可用。")
    }

    pub fn client(&self) -> Result<MutexGuard<'_, ClientRuntime>, String> {
        lock_client(&self.client)
    }

    /// Claims the host for one start, stop, or password change at a time.
    pub fn begin_host_operation(&self) -> Result<MutexGuard<'_, ()>, String> {
        self.host_operation
            .try_lock()
            .map_err(|_| "本机共享正在处理，请稍后重试。".to_string())
    }

    #[cfg(target_os = "macos")]
    pub fn try_begin_host_operation(&self) -> Option<MutexGuard<'_, ()>> {
        self.host_operation.try_lock().ok()
    }

    pub fn snapshot(&self) -> Result<Value, String> {
        snapshot::snapshot(self)
    }

    pub fn publish_state(&self) -> Result<(), String> {
        self.events.emit(events::STATE, self.snapshot()?);
        Ok(())
    }

    /// Stops the client stream and the host when the application exits.
    pub fn shutdown(&self) {
        if let Err(error) = self.client().and_then(|mut client| client.cancel(None)) {
            eprintln!("无法停止客户端串流：{error}");
        }
        match self.host.lock() {
            Ok(mut host) => {
                if let Err(error) = host.stop() {
                    eprintln!("无法停止 Sunshine：{error}");
                }
            }
            Err(_) => eprintln!("无法停止 Sunshine：主机状态不可用。"),
        }
    }
}

#[cfg(all(target_os = "windows", feature = "embedded-sunshine"))]
fn create_host(resources: &Path, user_data: &Path) -> Result<HostRuntime, String> {
    Ok(HostRuntime::new_embedded(
        user_data.join("host"),
        std::env::current_exe().map_err(|error| error.to_string())?,
        resources.join("host"),
    ))
}

#[cfg(not(all(target_os = "windows", feature = "embedded-sunshine")))]
fn create_host(resources: &Path, user_data: &Path) -> Result<HostRuntime, String> {
    let name = if cfg!(target_os = "windows") {
        "sunshine.exe"
    } else {
        "sunshine"
    };
    let executable = resources.join("host").join(name);
    #[cfg(target_os = "macos")]
    let executable = crate::platform::macos_host::prepare_macos_sunshine(resources, user_data)?
        .unwrap_or(executable);
    Ok(HostRuntime::new(user_data.join("host"), executable))
}
