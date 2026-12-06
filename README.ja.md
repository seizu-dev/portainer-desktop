# Portainer Desktop

[English](README.md) | 日本語

WSL 内の Docker 上で [Portainer CE](https://www.portainer.io/) を**アプリを開いている間だけ**動かし、自動でログインする Windows 向けデスクトップアプリです。

アプリを開くと Portainer が起動し、閉じると Portainer のコンテナを停止・削除します。Portainer のデータは Docker ボリュームに残ります。

> [!NOTE]
> 本プロジェクトは非公式です。Portainer.io とは関係がなく、承認も受けていません。「Portainer」はその権利者の商標です。

## 特徴

- アプリ起動時に WSL の Docker で Portainer CE を起動し、終了時に停止する
- 初回はイメージを自動で取得し、進捗を起動画面に表示する
- Portainer に自動でログインする。admin パスワードは初回に生成し、Windows 資格情報マネージャーに保存する
- Portainer は `127.0.0.1` のみに公開し、ポートは起動のたびに空いているものを選ぶ
- 異常終了で残ったコンテナは、次回起動時に片付ける
- 設定画面で WSL ディストリビューション・イメージ・コンテナ名・データボリュームを変更できる
- 多重起動しない（2 つ目を起動すると既存のウィンドウを前面に出す）

## 動作環境

- Windows 11（動作確認済み）。Windows 10 は未確認
- WSL 2 と、Docker Engine が動いている Linux ディストリビューション
  - 既定のディストリビューション: `Ubuntu-24.04`
  - rootless Docker で動作確認済み。rootful の Docker も、`sudo` なしでソケットにアクセスできれば動く想定
  - Docker Desktop は未確認
- Microsoft Edge WebView2 ランタイム（Windows 11 には標準で入っている）

ディストリビューション内で Docker が動いているかは次のコマンドで確認できます。

```powershell
wsl -d Ubuntu-24.04 docker info
```

## インストール

1. [Releases](https://github.com/seizu-dev/portainer-desktop/releases) から最新の `Portainer Desktop_<version>_x64-setup.exe` をダウンロードする
2. インストーラを実行する
3. スタートメニューから **Portainer Desktop** を起動する

ソースからビルドする場合は [ソースからのビルド](#ソースからのビルド) を参照してください。

## 使い方

1. アプリを起動すると、起動画面に進捗（Docker への接続、イメージの取得、Portainer の起動）が表示されます
2. Portainer の準備ができるとウィンドウが Portainer の画面に切り替わり、`admin` でログインした状態になります
3. ウィンドウを閉じる（または **ファイル > 終了**）と Portainer を停止します。コンテナの停止を待ってからアプリが終了します

起動に失敗した場合は、起動画面にエラーと **再試行**・**設定** ボタンが表示されます。

### メニュー

| メニュー | 動作 |
|---|---|
| ファイル > 設定...（`Ctrl+,`） | 設定画面を開く |
| ファイル > 終了 | Portainer を停止して終了する |
| ヘルプ > バージョン情報... | アプリのバージョンを表示する |

## 設定

設定は `%APPDATA%\local.portainer-desktop\config.json` に保存されます。設定画面で保存すると、Portainer を停止し、新しい設定で起動し直します。

| キー | 既定値 | 説明 |
|---|---|---|
| `distro` | `Ubuntu-24.04` | Docker が動いている WSL ディストリビューション |
| `image` | `portainer/portainer-ce:lts` | Portainer のイメージ |
| `container` | `portainer-desktop` | コンテナ名 |
| `volume` | `portainer_desktop_data` | Portainer のデータ（`/data`）用の名前付きボリューム |

## データの保存場所

| 内容 | 場所 |
|---|---|
| アプリの設定 | `%APPDATA%\local.portainer-desktop\config.json` |
| WebView のデータ（cookie・キャッシュ） | `%LOCALAPPDATA%\local.portainer-desktop\` |
| Portainer の admin パスワード | Windows 資格情報マネージャー → Windows 資格情報 → `portainer-desktop`（ユーザー `admin`） |
| Portainer のデータ | WSL ディストリビューション内の Docker ボリューム `portainer_desktop_data` |

パスワードはファイルやログには書き出しません。Portainer には bcrypt ハッシュだけを渡します。

> [!WARNING]
> Portainer が admin パスワードを設定するのは、データボリュームを初めて初期化するときだけです。ボリュームを残したまま資格情報だけを削除すると、アプリは Portainer が知らない新しいパスワードを生成するため、自動ログインに失敗します。資格情報とボリュームは一緒に削除してください。

## 仕組み

1. `wsl.exe -d <distro> --exec docker ...` で WSL 内の Docker を操作します。シェルを通さないので、引数はそのまま渡ります。専用の空の Docker 設定を使うため、`~/.docker/config.json`（`credsStore` など）の影響を受けません
2. Docker のソケットを `docker context inspect` から特定し、取れなければ `$XDG_RUNTIME_DIR/docker.sock` を使います
3. イメージが無ければ取得します
4. `--rm`、`-p 127.0.0.1:<port>:9000`、Docker ソケットとデータボリュームのマウント、`--admin-password <bcrypt ハッシュ>` を付けてコンテナを起動します
5. `/api/system/status` が 200 を返すまで待ち、ウィンドウに Portainer を表示して `/api/auth` でログインします
6. 終了時はコンテナを停止し（`--rm` により削除される）、その後アプリを終了します

Portainer のページからはアプリの IPC を呼べません。呼べるのはアプリ自身のローカルページ（起動画面と設定画面）だけです。

## ソースからのビルド

必要なもの: [Rust](https://www.rust-lang.org/tools/install)（stable）、[Node.js](https://nodejs.org/)、[Tauri の Windows 向け前提条件](https://tauri.app/start/prerequisites/)

```powershell
git clone https://github.com/seizu-dev/portainer-desktop.git
cd portainer-desktop
npm install

npm run dev     # 開発モードで起動
npm run build   # NSIS インストーラをビルド
```

インストーラは `src-tauri/target/release/bundle/nsis/` に出力されます。

## アンインストール

1. **設定 > アプリ** から **Portainer Desktop** をアンインストールする
2. データもすべて削除する場合:
   - `%APPDATA%\local.portainer-desktop\` と `%LOCALAPPDATA%\local.portainer-desktop\` を削除する
   - Windows 資格情報マネージャーから `portainer-desktop` を削除する
   - Docker のボリュームとイメージを削除する

     ```powershell
     wsl -d Ubuntu-24.04 docker volume rm portainer_desktop_data
     wsl -d Ubuntu-24.04 docker image rm portainer/portainer-ce:lts
     ```

## ライセンス

[MIT](LICENSE)

Portainer CE は独自のライセンスを持つ別のプロジェクトです。本アプリは Portainer を同梱しておらず、設定したイメージをレジストリから取得します。
