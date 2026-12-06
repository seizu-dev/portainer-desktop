mod config;
mod credentials;
mod docker;
mod portainer;

use config::Config;
use docker::Docker;
use serde::Serialize;
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::menu::{
    AboutMetadataBuilder, MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder,
};
use tauri::webview::PageLoadEvent;
use tauri::{
    AppHandle, Emitter, Manager, RunEvent, State, Url, WebviewUrl, WebviewWindowBuilder,
    WindowEvent,
};

const MAIN: &str = "main";
const SETTINGS: &str = "settings";
const MENU_SETTINGS: &str = "settings";
const MENU_QUIT: &str = "quit";

/// Ctrl+, で設定を開くための合図に使う URL のホスト。`.invalid` は予約済みで実在しない
const SIGNAL_HOST: &str = "portainer-desktop.invalid";

/// 全ページ（起動画面・Portainer）に注入するスクリプト。
/// WebView2 にフォーカスがあるとメニューのアクセラレータに Ctrl+, が届かないため、
/// ページ側で検知して合図用 URL への遷移を起こし、Rust の on_navigation で受け取る。
/// IPC は使わないので、Portainer のページに IPC を開放せずに済む。
const SHORTCUT_SCRIPT: &str = r#"
window.addEventListener('keydown', (e) => {
  if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && e.key === ',') {
    e.preventDefault();
    e.stopPropagation();
    location.href = 'http://portainer-desktop.invalid/open-settings';
  }
}, true);
"#;

#[derive(Debug, Clone, Serialize)]
struct Status {
    message: String,
    error: bool,
}

/// 起動中のコンテナ。停止時は作成したときの名前を使う（設定変更で名前が変わっても止められるように）
struct Running {
    docker: Docker,
    container: String,
}

struct AppState {
    config: Mutex<Config>,
    status: Mutex<Status>,
    /// 起動シーケンス（または設定変更による再起動）の実行中
    starting: AtomicBool,
    /// 終了処理を開始した
    shutting_down: AtomicBool,
    /// コンテナ停止が完了し、プロセスを終了してよい
    stopped: AtomicBool,
    /// 起動済みコンテナ。起動処理と停止処理の排他にも使う
    running: tokio::sync::Mutex<Option<Running>>,
    /// 自動ログイン待ち（ポート, スクリプト）。1 回だけ実行する
    login: Mutex<Option<(u16, String)>>,
    /// メインウィンドウの起動画面（ローカルページ）の URL
    splash_url: OnceLock<Url>,
}

fn report(app: &AppHandle, message: impl Into<String>, error: bool) {
    let status = Status {
        message: message.into(),
        error,
    };
    *app.state::<AppState>().status.lock().unwrap() = status.clone();
    let _ = app.emit("status", status);
}

fn free_port() -> Result<u16, String> {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| format!("空きポートを取得できません: {e}"))
}

fn spawn_startup(app: AppHandle) {
    let state = app.state::<AppState>();
    if state.shutting_down.load(SeqCst) || state.starting.swap(true, SeqCst) {
        return;
    }
    run_startup(app);
}

/// `starting` を立てた状態で呼ぶ。完了時に `starting` を下ろす
fn run_startup(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = startup(&app).await {
            report(&app, e, true);
        }
        app.state::<AppState>().starting.store(false, SeqCst);
    });
}

async fn startup(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let cfg = state.config.lock().unwrap().clone();

    report(
        app,
        format!("WSL ({}) の Docker に接続しています…", cfg.distro),
        false,
    );
    let docker = Docker::connect(&cfg.distro).await.map_err(|e| {
        format!(
            "WSL の Docker に接続できません。`systemctl --user status docker` を確認してください。\n{e}"
        )
    })?;

    if !docker.image_exists(&cfg.image).await {
        report(app, format!("{} を取得しています…", cfg.image), false);
        let handle = app.clone();
        docker
            .pull(&cfg.image, move |line| {
                let _ = handle.emit("progress", line);
            })
            .await
            .map_err(|e| format!("イメージの取得に失敗しました。\n{e}"))?;
    }

    report(app, "認証情報を準備しています…", false);
    let (password, hash) = tauri::async_runtime::spawn_blocking(|| {
        let pw = credentials::admin_password()?;
        let hash = credentials::bcrypt_hash(&pw)?;
        Ok::<_, String>((pw, hash))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("資格情報の準備に失敗しました。\n{e}"))?;

    report(app, "Portainer を起動しています…", false);
    let port = {
        // 終了処理と排他する。ロック中に終了要求が来た場合は起動後に終了処理側が止める
        let mut running = state.running.lock().await;
        if state.shutting_down.load(SeqCst) {
            return Ok(());
        }
        let mut last_err = String::new();
        let mut started = None;
        // Windows 側で選んだポートが WSL 側で使用中の場合に備えて数回試す
        for _ in 0..3 {
            let port = free_port()?;
            match docker
                .recreate_portainer(&cfg.container, &cfg.image, &cfg.volume, port, &hash)
                .await
            {
                Ok(_) => {
                    started = Some(port);
                    break;
                }
                Err(e) => last_err = e,
            }
        }
        let port = started.ok_or_else(|| format!("コンテナを起動できません。\n{last_err}"))?;
        *running = Some(Running {
            docker: docker.clone(),
            container: cfg.container.clone(),
        });
        port
    };

    report(app, "Portainer の応答を待っています…", false);
    portainer::wait_ready(port, Duration::from_secs(60)).await?;

    *state.login.lock().unwrap() = Some((port, portainer::login_script(&password)));
    let url = format!("http://127.0.0.1:{port}{}", portainer::STATUS_PATH)
        .parse()
        .map_err(|e| format!("URL が不正です: {e}"))?;
    let window = app
        .get_webview_window(MAIN)
        .ok_or("メインウィンドウがありません")?;
    window.navigate(url).map_err(|e| e.to_string())?;
    Ok(())
}

/// 起動中のコンテナを止める
async fn stop_running(state: &AppState) {
    let running = state.running.lock().await.take();
    if let Some(r) = running {
        let _ = tokio::time::timeout(Duration::from_secs(20), r.docker.stop(&r.container)).await;
    }
}

fn open_settings_window(app: &AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(SETTINGS) {
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(());
    }
    WebviewWindowBuilder::new(app, SETTINGS, WebviewUrl::App("settings.html".into()))
        .title("設定 - Portainer Desktop")
        .inner_size(560.0, 520.0)
        .resizable(false)
        .minimizable(false)
        .maximizable(false)
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn close_settings_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(SETTINGS) {
        let _ = w.close();
    }
}

#[tauri::command]
fn get_status(state: State<'_, AppState>) -> Status {
    state.status.lock().unwrap().clone()
}

#[tauri::command]
fn retry(app: AppHandle) {
    spawn_startup(app);
}

#[derive(Serialize)]
struct ConfigView {
    current: Config,
    defaults: Config,
}

#[tauri::command]
fn get_config(state: State<'_, AppState>) -> ConfigView {
    ConfigView {
        current: state.config.lock().unwrap().clone(),
        defaults: Config::default(),
    }
}

#[tauri::command]
async fn list_distros() -> Result<Vec<String>, String> {
    docker::list_distros().await
}

/// Windows では同期コマンド内でウィンドウを作るとデッドロックするため async にする
#[tauri::command]
async fn open_settings(app: AppHandle) -> Result<(), String> {
    open_settings_window(&app)
}

#[tauri::command]
async fn close_settings(app: AppHandle) {
    close_settings_window(&app);
}

/// 設定を保存し、Portainer を新しい設定で起動し直す
#[tauri::command]
async fn save_config(app: AppHandle, config: Config) -> Result<(), String> {
    let config = config.trimmed();
    config.validate()?;
    let distros = docker::list_distros().await?;
    if !distros.contains(&config.distro) {
        return Err(format!(
            "WSL ディストリビューション {} が見つかりません。",
            config.distro
        ));
    }

    let state = app.state::<AppState>();
    if state.shutting_down.load(SeqCst) {
        return Err("終了処理中です。".into());
    }
    if state.starting.swap(true, SeqCst) {
        return Err("Portainer の起動処理中です。完了してからもう一度保存してください。".into());
    }

    let dir = match app.path().app_config_dir() {
        Ok(dir) => dir,
        Err(e) => {
            state.starting.store(false, SeqCst);
            return Err(format!("設定フォルダを特定できません: {e}"));
        }
    };
    if let Err(e) = config.save(&dir) {
        state.starting.store(false, SeqCst);
        return Err(e);
    }
    *state.config.lock().unwrap() = config;
    close_settings_window(&app);

    // メインウィンドウを起動画面に戻してから、今のコンテナを止めて起動し直す
    *state.login.lock().unwrap() = None;
    report(
        &app,
        "設定を反映するため Portainer を停止しています…",
        false,
    );
    if let (Some(w), Some(url)) = (app.get_webview_window(MAIN), state.splash_url.get()) {
        let _ = w.navigate(url.clone());
    }
    stop_running(&state).await;
    run_startup(app.clone());
    Ok(())
}

/// 終了要求を受けたらコンテナを止めてから終了する
fn handle_exit(app: &AppHandle, api: &tauri::ExitRequestApi) {
    let state = app.state::<AppState>();
    if state.stopped.load(SeqCst) {
        return;
    }
    api.prevent_exit();
    if state.shutting_down.swap(true, SeqCst) {
        return;
    }
    for window in app.webview_windows().values() {
        let _ = window.hide();
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        stop_running(&state).await;
        state.stopped.store(true, SeqCst);
        app.exit(0);
    });
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window(MAIN) {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .on_page_load(|webview, payload| {
            if !matches!(payload.event(), PageLoadEvent::Finished) {
                return;
            }
            let url = payload.url();
            if url.host_str() != Some("127.0.0.1") || url.path() != portainer::STATUS_PATH {
                return;
            }
            let state = webview.state::<AppState>();
            let pending = {
                let mut login = state.login.lock().unwrap();
                match login.as_ref() {
                    Some((port, _)) if url.port() == Some(*port) => login.take(),
                    _ => None,
                }
            };
            if let Some((_, js)) = pending {
                let _ = webview.eval(js);
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_SETTINGS => {
                let _ = open_settings_window(app);
            }
            MENU_QUIT => app.exit(0),
            _ => {}
        })
        .on_window_event(|window, event| {
            // メインウィンドウを閉じたら設定ウィンドウも閉じ、アプリを終了させる
            if window.label() == MAIN && matches!(event, WindowEvent::Destroyed) {
                close_settings_window(window.app_handle());
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_status,
            retry,
            get_config,
            list_distros,
            open_settings,
            close_settings,
            save_config
        ])
        .setup(|app| {
            let config = app
                .path()
                .app_config_dir()
                .map(|dir| Config::load(&dir))
                .unwrap_or_default();
            app.manage(AppState {
                config: Mutex::new(config),
                status: Mutex::new(Status {
                    message: "準備しています…".into(),
                    error: false,
                }),
                starting: AtomicBool::new(false),
                shutting_down: AtomicBool::new(false),
                stopped: AtomicBool::new(false),
                running: tokio::sync::Mutex::new(None),
                login: Mutex::new(None),
                splash_url: OnceLock::new(),
            });

            let settings_item = MenuItemBuilder::with_id(MENU_SETTINGS, "設定(&S)...")
                .accelerator("CmdOrCtrl+,")
                .build(app)?;
            let quit_item = MenuItemBuilder::with_id(MENU_QUIT, "終了(&X)").build(app)?;
            let file_menu = SubmenuBuilder::new(app, "ファイル(&F)")
                .item(&settings_item)
                .separator()
                .item(&quit_item)
                .build()?;
            // バージョンは tauri.conf.json の version を使い、手書きで二重管理しない。
            // 標準の About 項目はダイアログ表示まで muda が受け持つので on_menu_event での処理は不要
            let about_metadata = AboutMetadataBuilder::new()
                .name(Some("Portainer Desktop"))
                .version(Some(app.package_info().version.to_string()))
                .build();
            let about_item = PredefinedMenuItem::about(
                app,
                Some("バージョン情報(&A)..."),
                Some(about_metadata),
            )?;
            let help_menu = SubmenuBuilder::new(app, "ヘルプ(&H)")
                .item(&about_item)
                .build()?;
            let menu = MenuBuilder::new(app)
                .item(&file_menu)
                .item(&help_menu)
                .build()?;

            let window = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
                .title("Portainer Desktop")
                .inner_size(1280.0, 800.0)
                .min_inner_size(800.0, 500.0)
                .menu(menu)
                .initialization_script(SHORTCUT_SCRIPT)
                .on_navigation({
                    let handle = app.handle().clone();
                    move |url| {
                        if url.host_str() != Some(SIGNAL_HOST) {
                            return true;
                        }
                        // ナビゲーションのコールバック内で直接ウィンドウを作らず、別タスクで開く
                        let handle = handle.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = open_settings_window(&handle);
                        });
                        false
                    }
                })
                .build()?;
            let _ = app.state::<AppState>().splash_url.set(window.url()?);

            spawn_startup(app.handle().clone());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build tauri app");

    app.run(|app, event| {
        if let RunEvent::ExitRequested { api, .. } = &event {
            handle_exit(app, api);
        }
    });
}
