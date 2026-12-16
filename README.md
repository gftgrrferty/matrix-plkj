# plkj

Rust + GPUI で作るデスクトップ向け Matrix クライアント（Windows / macOS / Linux）。
通常のチャットに加えて、Element Call / MatrixRTC の通話（LiveKit）に参加できます。

> 開発中です。詳細な README（ビルド手順・サーバー要件・セキュリティ設計）は実装の完成に合わせて更新します。
> 仕様は [docs/仕様書.md](docs/仕様書.md) を参照してください。

## 構成

| crate | 役割 |
| --- | --- |
| `plkj-core` | matrix-rust-sdk を使った同期・部屋・タイムライン・暗号化・OS鍵保管庫（UI非依存） |
| `plkj-call` | MatrixRTC（MSC4143）+ LiveKit（MSC4195）通話、メディアE2EE、画面/カメラキャプチャ |
| `plkj-hotkeys` | OSのホットキー登録APIによるグローバルキーバインド |
| `plkj-app` | GPUI によるUI（実行ファイル `plkj`） |
