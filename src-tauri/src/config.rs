use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE_NAME: &str = "config.json";

/// アプリ設定。`%APPDATA%\local.portainer-desktop\config.json` があれば読み込み、
/// 欠けている項目は既定値で補う。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Docker が動いている WSL ディストリビューション名
    pub distro: String,
    /// Portainer のイメージ
    pub image: String,
    /// コンテナ名
    pub container: String,
    /// データ保存用の名前付きボリューム
    pub volume: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            distro: "Ubuntu-24.04".into(),
            image: "portainer/portainer-ce:lts".into(),
            container: "portainer-desktop".into(),
            volume: "portainer_desktop_data".into(),
        }
    }
}

/// Docker のコンテナ名・ボリューム名として使える形式か（`[a-zA-Z0-9][a-zA-Z0-9_.-]*`）
fn is_docker_name(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

impl Config {
    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(dir.join(FILE_NAME))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("設定フォルダを作成できません: {e}"))?;
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(FILE_NAME), json).map_err(|e| format!("設定を保存できません: {e}"))
    }

    /// 前後の空白を取り除いた値を返す
    pub fn trimmed(&self) -> Self {
        Self {
            distro: self.distro.trim().into(),
            image: self.image.trim().into(),
            container: self.container.trim().into(),
            volume: self.volume.trim().into(),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.distro.is_empty() {
            return Err("WSL ディストリビューションを選択してください。".into());
        }
        if self.image.is_empty() || self.image.chars().any(char::is_whitespace) {
            return Err("イメージ名を空白なしで入力してください。".into());
        }
        if !is_docker_name(&self.container) {
            return Err("コンテナ名は英数字で始まり、英数字と _ . - だけを使ってください。".into());
        }
        if !is_docker_name(&self.volume) {
            return Err(
                "ボリューム名は英数字で始まり、英数字と _ . - だけを使ってください。".into(),
            );
        }
        Ok(())
    }
}
