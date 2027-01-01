[English](README.md) | [Русский](README.ru.md) | **日本語**

AmeOS
=====

AmeOS は、独自のデスクトップ環境 AmeDE（トップバー、ドック、クイックターミナル、
および Amaterasu・Sakura・OLED テーマ）のコンセプトを中心に構築された、
FreeBSD ベースの実験的なデスクトップ OS です。

<p align="center">
  <img src="ameos/previews/sakura.png" alt="Sakura テーマの AmeDE" width="100%">
</p>

<details>
<summary>スクリーンショット</summary>

<p align="center">
  <img src="ameos/previews/amaterasu.png" alt="Amaterasu テーマの AmeDE" width="49%">
  <img src="ameos/previews/oled.png" alt="OLED テーマの AmeDE" width="49%">
</p>
<p align="center">
  <img src="ameos/previews/control.png" alt="AmeDE のコントロールセンター" width="49%">
  <img src="ameos/previews/launcher.png" alt="AmeDE のアプリケーションランチャー" width="49%">
</p>

</details>

**現在の段階：実用レベルに近い半コンソールプロトタイプ。** コンパクトプロファイルの
フルビルドは完了しており、userland・GENERIC カーネル・ISO/USB インストールメディアが
生成され、チェックサム検証済みです。メディア起動、BIOS/UFS 環境でのオフラインインストール、
インストール済みシステムの起動も確認済みです（制限事項は検証レポートに記載）。
コンソールイメージとは別に、ソフトウェア [グラフィックス API](ameos/graphics/README.md) 上で
動作する [AmeDE ウィンドウプロトタイプ](ameos/desktop/README.md) も利用できます。
詳細は [ベースイメージ検証レポート](ameos/docs/validation-2026-11.md) を参照してください。

- [プロジェクト公式サイト](https://ameos.umi-kujou.ru/)
- [AmeOS 独自コンポーネント](ameos/README.md)
- [ビルド手順](ameos/docs/build.md)
- [アーキテクチャ](ameos/docs/architecture.md)
- [開発ロードマップと完了基準](ameos/docs/roadmap.md)

現在のベースは FreeBSD 16.0-CURRENT です。ベースとなるアップストリームリビジョンは
[ameos/base-revision](ameos/base-revision) に固定されています（このファイルがソースツリーを
自動更新することはありません）。初期プロファイル `base-amd64` は GENERIC カーネルと
FreeBSD 標準の ISO/USB 作成ツールのみを使用し、外部パッケージには依存しません。
フルビルドには専用の FreeBSD/amd64 VM が必要です。Windows/Git Bash ではビルド計画の
確認や管理スクリプトのテストを実行できます。

リポジトリルートから POSIX シェルでビルド計画をプレビューする（ファイルは作成されません）：

```sh
sh ameos/scripts/build-release.sh --plan --workdir /var/tmp/ameos-base-001
```

このコマンドでは、親ディレクトリが既に存在しており、作業ディレクトリ自体は
まだ存在していない必要があります。AmeOS の変更は継承元の FreeBSD ソースツリーと
分離して管理されています。元のライセンスおよび著作権表示は保持されます。
詳細は [COPYRIGHT](COPYRIGHT) を参照してください。

FreeBSD ソースツリー（アップストリーム参照）
--------------------------------------------
ここは FreeBSD ソースディレクトリのトップレベルです。

FreeBSD は、現代のサーバー、デスクトップ、組み込みプラットフォームを支える
オペレーティングシステムであり、大規模なコミュニティによって 30 年以上にわたり
継続的に開発されています。高度なネットワーク・セキュリティ・ストレージ機能を備え、
数多くの大規模 Web サイトや組み込みネットワーク／ストレージ機器で採用されています。

著作権情報については、このディレクトリ内の [COPYRIGHT](COPYRIGHT) を参照してください。
一部のソースには個別の著作権情報が含まれているため、該当するディレクトリもあわせて確認してください。

このディレクトリの Makefile は、FreeBSD ソースツリーの一部または全体をビルドするための
各種ターゲットを提供しています。`make(1)` 変数の設定などの詳細は、`build(7)`、`config(8)`、
[FreeBSD ハンドブック（userland のビルド）](https://docs.freebsd.org/en/books/handbook/cutting-edge/#makeworld)、
および [カーネル構築ハンドブック](https://docs.freebsd.org/en/books/handbook/kernelconfig/) を参照してください。

FreeBSD がサポートする CPU アーキテクチャとプラットフォームについては、
[FreeBSD 公式サイトの Platforms ページ](https://www.freebsd.org/platforms/) を参照してください。

公式の FreeBSD 起動可能イメージは [リリースページ](https://download.freebsd.org/ftp/releases/ISO-IMAGES/) から入手できます。

ソースツリー構成
----------------
| ディレクトリ | 説明 |
| ------------ | ---- |
| bin | システム／ユーザーコマンド |
| cddl | CDDL（Common Development and Distribution License）下のサードパーティ製ソフトウェア |
| contrib | サードパーティ製ソフトウェアのソースコード |
| crypto | 暗号ライブラリおよびコマンドのソースコード（[crypto/README](crypto/README) を参照） |
| etc | `/etc` 用テンプレートファイル |
| include | システムインクルードファイル |
| kerberos5 | Kerberos 5（Heimdal）用ビルドシステム |
| krb5 | Kerberos 5（MIT）用ビルドシステム |
| lib | システムライブラリ |
| libexec | 他のコマンドやデーモンから実行されるシステムコマンド |
| packages | ベースシステムパッケージ |
| release | リリースおよび VM イメージ構築用の Makefile とスクリプト |
| rescue | 静的リンクされた `/rescue` コマンド用ビルドシステム |
| sbin | システムコマンド |
| secure | 暗号ライブラリおよびコマンド（Kerberos を除く） |
| share | 共有リソース |
| stand | ブートローダーのソースコード |
| sys | カーネルソース（[sys/README.md](sys/README.md) を参照） |
| targets | 実験的な `DIRDEPS_BUILD` サポート |
| tests | Kyua で実行可能なテスト（詳細は [tests/README](tests/README) を参照） |
| tools | 補助ユーティリティおよびテスト（通常ビルドには含まれません） |
| usr.bin | ユーザーコマンド |
| usr.sbin | システム管理コマンド |

ソースツリーを FreeBSD プロジェクトの開発ブランチと同期する方法については、
[FreeBSD ハンドブック](https://docs.freebsd.org/en/books/handbook/cutting-edge/#current-stable) を参照してください。
