use rand::{RngExt, distr::Alphanumeric};

const SERVICE: &str = "portainer-desktop";
const USER: &str = "admin";

/// Portainer の admin パスワードを Windows 資格情報マネージャーから取得する。
/// 未保存なら 32 文字のランダム値を生成して保存する。
pub fn admin_password() -> Result<String, String> {
    let entry = keyring::Entry::new(SERVICE, USER).map_err(|e| e.to_string())?;
    match entry.get_password() {
        Ok(pw) => Ok(pw),
        Err(keyring::Error::NoEntry) => {
            let pw: String = rand::rng()
                .sample_iter(Alphanumeric)
                .take(32)
                .map(char::from)
                .collect();
            entry.set_password(&pw).map_err(|e| e.to_string())?;
            Ok(pw)
        }
        Err(e) => Err(e.to_string()),
    }
}

/// `--admin-password` に渡す bcrypt ハッシュを作る
pub fn bcrypt_hash(password: &str) -> Result<String, String> {
    bcrypt::hash(password, bcrypt::DEFAULT_COST).map_err(|e| e.to_string())
}
