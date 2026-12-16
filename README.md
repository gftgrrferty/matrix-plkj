# plkj

Rust + [GPUI](https://www.gpui.rs/) で作ったデスクトップ向け Matrix クライアントです（Windows / macOS / Linux）。
通常のチャットに加えて、Element Call / MatrixRTC の通話（LiveKit）にそのまま参加できます。

- チャット: エンドツーエンド暗号化、返信・編集・リアクション・ピン留め、画像とファイル、メンション、既読
- 暗号化: 絵文字によるデバイス認証、リカバリーキーでの復元、鍵バックアップ、クロス署名
- 通話: Element Call と同じ通話に参加、メディアのエンドツーエンド暗号化、画面共有、カメラ、リアクション、挙手
- グローバルキーバインド: マイク・スピーカーのミュート、プッシュトゥトーク、画面共有など

仕様は [docs/仕様書.md](docs/仕様書.md) にあります。

## 目次

- [ビルド](#ビルド)
- [サーバー要件](#サーバー要件)
- [使い方](#使い方)
- [データの保存場所](#データの保存場所)
- [セキュリティ設計](#セキュリティ設計)
- [既知の制限](#既知の制限)
- [構成](#構成)
- [ライセンス](#ライセンス)

## ビルド

共通で必要なもの:

- Rust 1.88 以降（edition 2024。`rustup` で入れた stable で可）
- ネットワーク接続（初回ビルド時に LiveKit の `webrtc-sys` が GitHub Releases からビルド済み libwebrtc を取得します）

```bash
git clone https://github.com/gftgrrferty/plkj-client-claude.git
```

```bash
cd plkj-client-claude
```

### Linux

libwebrtc が Chromium 同梱の libc++ でビルドされているため、**clang 21 以上**が必要です（GCC では ABI が合わずビルドが止まります）。

Ubuntu / Debian の例:

```bash
sudo apt install build-essential pkg-config libglib2.0-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libwayland-dev libfontconfig-dev libfreetype-dev libx11-dev libx11-xcb-dev libvulkan1 linux-libc-dev
```

clang 21 は [apt.llvm.org](https://apt.llvm.org/) から入れられます:

```bash
wget -qO- https://apt.llvm.org/llvm.sh | sudo bash -s -- 21
```

ビルド（`CC` / `CXX` に clang 21 を指定）:

```bash
CC=clang-21 CXX=clang++-21 cargo build --release
```

実行ファイルは `target/release/plkj` にできます。

実行時に必要なもの:

- Secret Service（GNOME Keyring または KWallet）。無い環境では起動時にエラーになります（平文保存はしません）
- 画面共有: X11 ではそのまま、Wayland では xdg-desktop-portal（PipeWire）経由
- 音声: PulseAudio または PipeWire（pipewire-pulse）
- ファイルの選択・保存ダイアログ: xdg-desktop-portal（GNOME / KDE などのデスクトップ環境には通常入っています）

### macOS

- Xcode Command Line Tools（`xcode-select --install`）

```bash
cargo build --release
```

初回の通話時に「マイク」「カメラ」、画面共有時に「画面収録」の許可を求められます。拒否した場合はシステム設定 → プライバシーとセキュリティ から許可してください。

### Windows

- Visual Studio 2022 Build Tools（「C++ によるデスクトップ開発」ワークロード）

```powershell
cargo build --release
```

実行ファイルは `target\release\plkj.exe` です。起動時のエラーは `%APPDATA%\plkj\plkj\data\startup-error.txt` に書き出されます。

### ログ

環境変数 `PLKJ_LOG` で出力を変えられます（`tracing` のフィルタ書式）。トークン・鍵・メッセージ本文は出力しません。

```bash
PLKJ_LOG=info,plkj_call=debug ./target/release/plkj
```

## サーバー要件

### チャット

| 要件 | 内容 |
| --- | --- |
| Simplified Sliding Sync（MSC4186） | Synapse は標準で対応 |
| 認証付きメディア | Matrix v1.11 以降の `/_matrix/client/v1/media/*` |
| パスワードログイン | SSO・新規登録は未対応 |
| ユーザー検索 | ユーザーディレクトリ（`/_matrix/client/v3/user_directory/search`）。Synapse の既定では「同じ部屋にいる人」と公開部屋のメンバーしか見つかりません。サーバー上の全員を探せるようにするには `user_directory: { search_all_users: true }` を設定します。見つからない相手も `@user:example.com` を直接入れれば招待・DM できます |

### 通話（MatrixRTC）

通話には LiveKit と、その認証サービスが必要です。Element Call が使える環境ならそのまま使えます。

| 要件 | 内容 |
| --- | --- |
| LiveKit SFU | [livekit-server](https://github.com/livekit/livekit) |
| 認証サービス | [lk-jwt-service](https://github.com/element-hq/lk-jwt-service)（または Synapse 1.167 以降でアプリケーションサービス経由の MSC4195） |
| トランスポートの公開 | `GET /_matrix/client/v1/rtc/transports`（MSC4143）。無い場合は `.well-known/matrix/client` の `org.matrix.msc4143.rtc_foci` |
| 遅延イベント（MSC4140） | クラッシュ・回線断のときに通話の参加表示を自動で消すため |

plkj はトークン取得で次の順に試します。

1. 新方式 `POST /_matrix/client/v1/rtc/livekit/get_token`（ホームサーバー経由）
2. 旧方式 lk-jwt-service の `/get_token`（OpenID トークン）
3. さらに古い `/sfu/get`

Synapse（`homeserver.yaml`）の設定例:

```yaml
experimental_features:
  msc3266_enabled: true   # 部屋のサマリー
  msc4222_enabled: true   # sync の state_after

# 遅延イベント（MSC4140）。通話の参加表示の自動解除に使う
max_event_delay_duration: 24h

# 通話トランスポート（MSC4143）
matrix_rtc:
  transports:
    - type: livekit
      livekit_service_url: "https://matrix-rtc.example.com/livekit/jwt"
```

`.well-known/matrix/client` で公開する場合:

```json
{
  "m.homeserver": { "base_url": "https://matrix.example.com" },
  "org.matrix.msc4143.rtc_foci": [
    { "type": "livekit", "livekit_service_url": "https://matrix-rtc.example.com/livekit/jwt" }
  ]
}
```

LiveKit と lk-jwt-service の構築手順は Element Call の [self_hosting.md](https://github.com/element-hq/element-call/blob/livekit/docs/self_hosting.md) を参照してください。

## 使い方

1. ホームサーバー（空欄ならユーザー ID から自動で探します）、ユーザー名、パスワードを入れて Enter
2. 新しいアカウントなら、表示されるリカバリーキーを控えます（アプリには保存されません）
3. 既存のアカウントなら、他のデバイスで絵文字を見比べて認証するか、リカバリーキーを入力します
4. 部屋の右上の電話ボタンで通話を開始します。誰かが通話中の部屋には「通話に参加（n人）」が出ます
   - DM で通話を始めると相手を 30 秒間呼び出します。相手が拒否するか応答が無ければ自動で切れます
5. 表示言語は 設定 → アカウント → 言語 で日本語と英語を切り替えられます（すぐに反映されます）

主なショートカット:

| 操作 | macOS | Windows / Linux |
| --- | --- | --- |
| 部屋を検索 | ⌘K | Ctrl+K |
| 設定 | ⌘, | Ctrl+, |

グローバルキーバインド（アプリが前面に無くても効く）は 設定 → キーボード で登録します。

## データの保存場所

| OS | 場所 |
| --- | --- |
| Linux | `~/.local/share/plkj/`（設定は `~/.config/plkj/`） |
| macOS | `~/Library/Application Support/dev.plkj.plkj/` |
| Windows | `%APPDATA%\plkj\plkj\` |

ここにあるのは暗号化されたデータベースと設定です。アクセストークンと暗号化鍵は OS の鍵保管庫（サービス名 `dev.plkj.plkj`）にだけ保存されます。

## セキュリティ設計

| 項目 | 方針 |
| --- | --- |
| アクセストークン・DB 暗号化鍵 | OS の保管庫にのみ保存（macOS Keychain / Windows Credential Manager / Linux Secret Service） |
| 保管庫が使えない場合 | 平文保存に落とさず、起動時にエラーにする |
| パスワード | 保存しない（ログイン時と、デバイス削除などの再認証時にだけ使う） |
| ローカルストア | matrix-rust-sdk の SQLite ストアを、保管庫の鍵で暗号化 |
| 部屋の鍵の共有 | 未署名（未認証）のデバイスには共有しない |
| クロス署名 | サーバーにアイデンティティが無いときだけ初期化。既存アカウントでは上書きしない |
| リカバリーキー | 入力時に使うだけで保存しない（メモリ上も使用後に消去） |
| 通話のメディア鍵 | Olm で暗号化された to-device だけ受け付け、平文で届いた鍵は破棄 |
| HTML メッセージ | 許可したタグだけ表示し、画像などの外部リソースは自動で読み込まない |
| リンク | `https` / `http` / `mailto` / `matrix` だけ開く |
| ログ | トークン・鍵・メッセージ本文・通話鍵を出力しない |
| テレメトリ | クラッシュレポート・アナリティクスは送らない |
| 自動更新 | なし（署名検証できない自動更新は行わない） |
| キー入力 | 切替系は OS のホットキー登録 API を使い、登録した組み合わせだけを受け取る。プッシュトゥトークは登録した1キーの状態だけを見て、記録・保存・送信はしない。全キー入力の監視はしない |
| 依存クレート | `cargo deny check` でライセンス・脆弱性・取得元を確認（[deny.toml](deny.toml)） |

## 既知の制限

- **Wayland**: グローバルキーバインドは X11 のホットキー登録を使うため、Wayland ネイティブのアプリには届きません（XWayland で動くアプリが前面のときは効きます）
- **画面共有（Wayland）**: OS の選択ダイアログが出るため、アプリ内の画面一覧は空になることがあります
- **表示言語**: 日本語と英語のみです
- 未対応: ウィジェット、スレッド、投票、旧来の 1:1 通話、複数アカウント、SSO、新規登録、録画、ボイスメッセージ、ステッカー送信、公開部屋の検索、全文検索
- 入れないもの: Labs、位置情報の共有

## 構成

| クレート | 役割 |
| --- | --- |
| `plkj-core` | matrix-rust-sdk を使った同期・部屋・タイムライン・暗号化・OS 鍵保管庫（UI 非依存） |
| `plkj-call` | MatrixRTC（MSC4143）+ LiveKit（MSC4195）の通話、メディア E2EE、画面・カメラの取り込み |
| `plkj-hotkeys` | OS のホットキー登録 API によるグローバルキーバインド |
| `plkj-app` | GPUI による UI（実行ファイル `plkj`） |

UI（GPUI）と Matrix の処理は別スレッドで動き、チャネルでコマンドとイベントをやり取りします。

テスト:

```bash
cargo test --workspace
```

## ライセンス

Apache-2.0
