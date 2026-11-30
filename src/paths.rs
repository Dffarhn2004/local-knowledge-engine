use crate::error::LkeError;
use std::path::PathBuf;
#[derive(Clone, Debug)]
pub struct DataPaths {
    pub root: PathBuf,
    pub data: PathBuf,
    pub config: PathBuf,
    pub auth: PathBuf,
    pub backups: PathBuf,
    pub models: PathBuf,
    pub logs: PathBuf,
    pub run: PathBuf,
}
impl DataPaths {
    pub fn resolve() -> Result<Self, LkeError> {
        let root = if let Some(v) = std::env::var_os("LKE_DATA_DIR") {
            PathBuf::from(v)
        } else if cfg!(windows) {
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .map(|p| p.join("LKE"))
                .ok_or_else(|| LkeError::Input("LOCALAPPDATA missing; set LKE_DATA_DIR".into()))?
        } else if let Some(v) = std::env::var_os("XDG_DATA_HOME") {
            PathBuf::from(v).join("LKE")
        } else {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|p| p.join(".local/share/LKE"))
                .ok_or_else(|| LkeError::Input("HOME missing; set LKE_DATA_DIR".into()))?
        };
        Ok(Self::from_root(root))
    }
    pub fn from_root(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            data: root.join("data"),
            config: root.join("config"),
            auth: root.join("auth"),
            backups: root.join("backups"),
            models: root.join("models"),
            logs: root.join("logs"),
            run: root.join("run"),
            root,
        }
    }
    pub fn database(&self) -> PathBuf {
        self.data.join("lke.sqlite3")
    }
    pub fn create(&self) -> Result<(), LkeError> {
        for p in [
            &self.root,
            &self.data,
            &self.config,
            &self.auth,
            &self.backups,
            &self.models,
            &self.logs,
            &self.run,
        ] {
            std::fs::create_dir_all(p)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))?;
            }
        }
        Ok(())
    }
}
