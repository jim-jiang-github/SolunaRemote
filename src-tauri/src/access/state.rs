//! The persisted access configuration of this device: code, key, and password.

use super::{
    address::default_address,
    code::{decode_address, decode_legacy_address, encode_address, make_code, validate_code},
    key::{decode_key, encode_key, password_key},
    protect::{protect_password, unprotect_password},
};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    net::Ipv4Addr,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
struct SavedAccess {
    code: String,
    address: Option<String>,
    key: Option<String>,
    #[serde(default)]
    protected_password: Option<String>,
}

pub struct AccessState {
    file: PathBuf,
    pub code: String,
    pub address: Option<Ipv4Addr>,
    pub key: Option<Vec<u8>>,
    password: Option<String>,
    pub(super) temporary: bool,
    pub(super) protected_password: Option<String>,
    pub error: Option<String>,
    pub rejected_auth: u64,
}

impl AccessState {
    pub fn open(directory: &Path) -> Result<Self, String> {
        Self::open_with_address(directory, default_address())
    }

    pub(super) fn open_with_address(
        directory: &Path,
        address: Option<Ipv4Addr>,
    ) -> Result<Self, String> {
        let file = directory.join("access.json");
        let (mut state, should_save) = match fs::read(&file) {
            Ok(bytes) => {
                let saved: SavedAccess = serde_json::from_slice(&bytes)
                    .map_err(|error| format!("无法读取访问配置，原文件已保留：{error}"))?;
                let key = saved.key.as_deref().map(decode_key).transpose()?;
                let saved_address = saved
                    .address
                    .as_deref()
                    .and_then(|value| value.parse::<Ipv4Addr>().ok())
                    .or_else(|| decode_legacy_address(&saved.code))
                    .or_else(|| decode_address(&saved.code));
                let current_code = match address {
                    Some(address) => Some(encode_address(address)?),
                    None => None,
                };
                let new_code = || match &current_code {
                    Some(code) => Ok(code.clone()),
                    None => make_code(),
                };
                if saved.code.len() == 12 && decode_legacy_address(&saved.code).is_some() {
                    (Self::new(file.clone(), new_code()?, address, None), true)
                } else if let Ok(code) = validate_code(&saved.code) {
                    if address.is_some_and(|ip| {
                        saved_address == Some(ip) && decode_address(&code) == Some(ip)
                    }) {
                        let mut state = Self::new(file.clone(), code, address, key);
                        state.restore_password(saved.protected_password)?;
                        (state, false)
                    } else if address.is_none() && saved_address.is_none() {
                        let mut state = Self::new(file.clone(), code, address, key);
                        state.restore_password(saved.protected_password)?;
                        (state, false)
                    } else {
                        (Self::new(file.clone(), new_code()?, address, None), true)
                    }
                } else {
                    (Self::new(file.clone(), new_code()?, address, None), true)
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let code = match address {
                    Some(address) => encode_address(address)?,
                    None => make_code()?,
                };
                (Self::new(file.clone(), code, address, None), true)
            }
            Err(error) => return Err(format!("无法读取访问配置，原文件已保留：{error}")),
        };
        if should_save {
            state.save()?;
        }
        if state.key.is_none() && state.address.is_some() {
            state.generate_temporary()?;
        }
        Ok(state)
    }

    fn new(file: PathBuf, code: String, address: Option<Ipv4Addr>, key: Option<Vec<u8>>) -> Self {
        Self {
            file,
            code,
            address,
            key,
            password: None,
            temporary: false,
            protected_password: None,
            error: None,
            rejected_auth: 0,
        }
    }

    pub fn set_password(&mut self, password: &str) -> Result<(), String> {
        let address =
            default_address().ok_or_else(|| "未检测到可用网络，请连接网络后重试。".to_string())?;
        let code = encode_address(address)?;
        let key = password_key(password, &code)?;
        let protected_password = protect_password(password)?;
        let previous = (
            self.code.clone(),
            self.address,
            self.key.clone(),
            self.password.clone(),
            self.temporary,
            self.protected_password.clone(),
        );
        self.code = code;
        self.address = Some(address);
        self.key = Some(key);
        self.password = Some(password.to_owned());
        self.temporary = false;
        self.protected_password = protected_password;
        if let Err(error) = self.save() {
            (
                self.code,
                self.address,
                self.key,
                self.password,
                self.temporary,
                self.protected_password,
            ) = previous;
            return Err(error);
        }
        Ok(())
    }

    fn generate_temporary(&mut self) -> Result<(), String> {
        const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
        let rng = SystemRandom::new();
        let mut password = String::with_capacity(8);
        while password.len() < 8 {
            let mut byte = [0u8; 1];
            rng.fill(&mut byte)
                .map_err(|_| "无法生成临时密码。".to_string())?;
            let limit = 256 - 256 % ALPHABET.len();
            if usize::from(byte[0]) < limit {
                password.push(char::from(ALPHABET[usize::from(byte[0]) % ALPHABET.len()]));
            }
        }
        self.key = Some(password_key(&password, &self.code)?);
        self.password = Some(password);
        self.temporary = true;
        Ok(())
    }

    pub fn password(&self) -> Option<&str> {
        self.password.as_deref()
    }

    pub fn is_temporary(&self) -> bool {
        self.temporary
    }

    fn restore_password(&mut self, protected: Option<String>) -> Result<(), String> {
        if let Some(value) = protected {
            let password = unprotect_password(&value)?;
            if self.key.as_ref() != Some(&password_key(&password, &self.code)?) {
                return Err("保存的密码与访问密钥不匹配，原配置已保留。".into());
            }
            self.password = Some(password);
            self.protected_password = Some(value);
        }
        Ok(())
    }

    pub(super) fn save(&self) -> Result<(), String> {
        let parent = self
            .file
            .parent()
            .ok_or_else(|| "无法定位访问配置目录。".to_string())?;
        fs::create_dir_all(parent).map_err(|error| format!("无法创建访问配置目录：{error}"))?;
        let saved = SavedAccess {
            code: self.code.clone(),
            address: self.address.map(|address| address.to_string()),
            key: if self.temporary {
                None
            } else {
                self.key.as_deref().map(encode_key)
            },
            protected_password: self.protected_password.clone(),
        };
        let bytes =
            serde_json::to_vec(&saved).map_err(|error| format!("无法保存访问配置：{error}"))?;
        let temporary = parent.join(format!("access-{}.tmp", uuid::Uuid::new_v4()));
        let result = (|| {
            use std::io::Write;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)
                .map_err(|error| format!("无法创建访问配置临时文件：{error}"))?;
            file.write_all(&bytes)
                .and_then(|_| file.sync_all())
                .map_err(|error| format!("无法写入访问配置：{error}"))?;
            fs::rename(&temporary, &self.file).map_err(|error| format!("无法保存访问配置：{error}"))
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
}
