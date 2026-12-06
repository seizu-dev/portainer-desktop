//! WSL 内の Docker を `wsl.exe --exec docker ...` で操作する薄いラッパー。
//!
//! `--exec` はシェルを通さないので、引数（bcrypt ハッシュの `$` など）はそのまま渡る。
//! アプリ専用の空の `--config` と明示した `-H` を付けるので、ユーザーの
//! `~/.docker/config.json`（credsStore / currentContext）の影響を受けない。

use std::process::{Output, Stdio};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const APP_DOCKER_CONFIG: &str = "/tmp/portainer-desktop/docker-config";

#[derive(Debug, Clone)]
pub struct Docker {
    distro: String,
    /// WSL 側の Docker ソケットパス（例: /run/user/1000/docker.sock）
    socket: String,
}

/// `wsl.exe -d <distro> --exec <program>` のコマンドを作る
fn wsl(distro: &str, program: &str) -> Command {
    let mut cmd = Command::new("wsl.exe");
    cmd.args(["-d", distro, "--exec", program])
        // wsl.exe 自身のメッセージを UTF-8 で出させる（未対応の版向けに decode でも UTF-16 を扱う）
        .env("WSL_UTF8", "1")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// wsl.exe 自体のメッセージは UTF-16LE、Linux 側プロセスの出力は UTF-8 なので両方に対応する
fn decode(bytes: &[u8]) -> String {
    // 正しい UTF-8 で NUL を含まなければ UTF-8。それ以外は UTF-16LE とみなす
    // （日本語の UTF-16 は NUL バイトが少なく、UTF-8 としては不正になる）
    match std::str::from_utf8(bytes) {
        Ok(s) if !s.contains('\0') => s.to_string(),
        _ if bytes.len() % 2 == 0 => {
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn into_result(out: Output) -> Result<String, String> {
    if out.status.success() {
        Ok(decode(&out.stdout).trim().to_string())
    } else {
        let mut msg = decode(&out.stderr).trim().to_string();
        if msg.is_empty() {
            msg = decode(&out.stdout).trim().to_string();
        }
        Err(msg)
    }
}

async fn output(mut cmd: Command) -> Result<String, String> {
    let out = cmd
        .output()
        .await
        .map_err(|e| format!("wsl.exe を起動できません: {e}"))?;
    into_result(out)
}

/// インストール済みの WSL ディストリビューション名の一覧（`wsl.exe -l -q`）
pub async fn list_distros() -> Result<Vec<String>, String> {
    let mut cmd = Command::new("wsl.exe");
    cmd.args(["-l", "-q"])
        .env("WSL_UTF8", "1")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .creation_flags(CREATE_NO_WINDOW);
    let text = output(cmd).await?;
    Ok(text
        .lines()
        .map(|l| l.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}'))
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect())
}

impl Docker {
    /// ソケットパスを特定し、daemon に届くことを確認する
    pub async fn connect(distro: &str) -> Result<Self, String> {
        let socket = Self::detect_socket(distro).await?;
        let docker = Self {
            distro: distro.to_string(),
            socket,
        };
        docker
            .run(&["version", "--format", "{{.Server.Version}}"])
            .await
            .map_err(|e| format!("Docker daemon に接続できません: {e}"))?;
        Ok(docker)
    }

    async fn detect_socket(distro: &str) -> Result<String, String> {
        // ユーザーの現在の context が指すソケットを使う（rootless なら /run/user/<uid>/docker.sock）
        let mut cmd = wsl(distro, "docker");
        cmd.args([
            "context",
            "inspect",
            "--format",
            "{{.Endpoints.docker.Host}}",
        ]);
        if let Ok(host) = output(cmd).await {
            if let Some(path) = host.strip_prefix("unix://") {
                if !path.is_empty() {
                    return Ok(path.to_string());
                }
            }
        }
        // フォールバック: rootless の既定位置
        let mut cmd = wsl(distro, "sh");
        cmd.args(["-c", "printf %s \"$XDG_RUNTIME_DIR\""]);
        let dir = output(cmd).await?;
        if dir.is_empty() {
            return Err(format!("{distro} で Docker のソケットを特定できません"));
        }
        Ok(format!("{dir}/docker.sock"))
    }

    fn docker_cmd(&self, args: &[&str]) -> Command {
        let mut cmd = wsl(&self.distro, "docker");
        cmd.args(["--config", APP_DOCKER_CONFIG, "-H"])
            .arg(format!("unix://{}", self.socket))
            .args(args);
        cmd
    }

    pub async fn run(&self, args: &[&str]) -> Result<String, String> {
        output(self.docker_cmd(args)).await
    }

    pub async fn image_exists(&self, image: &str) -> bool {
        self.run(&["image", "inspect", "--format", "{{.Id}}", image])
            .await
            .is_ok()
    }

    /// `docker pull` を実行し、出力を 1 行ずつ `on_line` に渡す
    pub async fn pull(&self, image: &str, mut on_line: impl FnMut(String)) -> Result<(), String> {
        let mut cmd = self.docker_cmd(&["pull", image]);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("wsl.exe を起動できません: {e}"))?;
        if let Some(stdout) = child.stdout.take() {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                on_line(line);
            }
        }
        let out = child.wait_with_output().await.map_err(|e| e.to_string())?;
        into_result(out).map(|_| ())
    }

    /// 既存コンテナを消してから Portainer を起動する。成功したらコンテナ ID を返す
    pub async fn recreate_portainer(
        &self,
        name: &str,
        image: &str,
        volume: &str,
        port: u16,
        admin_hash: &str,
    ) -> Result<String, String> {
        let _ = self.run(&["rm", "-f", name]).await;
        let publish = format!("127.0.0.1:{port}:9000");
        let sock_bind = format!("{}:/var/run/docker.sock", self.socket);
        let data_bind = format!("{volume}:/data");
        self.run(&[
            "run",
            "-d",
            "--rm",
            "--name",
            name,
            "--label",
            "app=portainer-desktop",
            "-p",
            &publish,
            "-v",
            &sock_bind,
            "-v",
            &data_bind,
            image,
            "-H",
            "unix:///var/run/docker.sock",
            "--admin-password",
            admin_hash,
        ])
        .await
    }

    pub async fn stop(&self, name: &str) -> Result<(), String> {
        self.run(&["stop", "-t", "5", name]).await.map(|_| ())
    }
}
