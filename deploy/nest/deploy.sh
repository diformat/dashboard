#!/usr/bin/env bash
set -euo pipefail

# Script deploy / update binary Rust x86_64 di Hack Club Nest
# Menghindari `cargo build` di server 2 GB RAM supaya tidak OOM.
#
# Penggunaan:
#   chmod +x deploy.sh
#   REPO="diformat/dashboard" APP_DIR="$HOME/diformat-dashboard" ./deploy.sh
#   (Opsional) VERSION="v0.1.0" untuk pin versi tertentu.

REPO="${REPO:-diformat/dashboard}"
if [ -z "${APP_DIR:-}" ]; then
  if [ -d "/srv/diformat-dashboard" ] && [ ! -d "$HOME/diformat-dashboard" ]; then
    APP_DIR="/srv/diformat-dashboard"
  else
    APP_DIR="$HOME/diformat-dashboard"
  fi
fi
SERVICE_NAME="${SERVICE_NAME:-diformat-dashboard}"
ASSET_NAME="diformat-dashboard-linux-x86_64.tar.gz"
VERSION="${VERSION:-latest}"

mkdir -p "$APP_DIR/data" "$APP_DIR/backups"

# Backup SQLite otomatis sebelum replace binary
DB_FILE="$APP_DIR/data/dashboard.db"
if [ -f "$DB_FILE" ]; then
  BACKUP_FILE="$APP_DIR/backups/dashboard-$(date +%Y%m%d-%H%M%S).db"
  if command -v sqlite3 >/dev/null 2>&1; then
    sqlite3 "$DB_FILE" ".backup '$BACKUP_FILE'"
  else
    cp "$DB_FILE" "$BACKUP_FILE"
  fi
  echo "Backup SQLite tersimpan di $BACKUP_FILE"
fi

if [ "$VERSION" = "latest" ]; then
  DOWNLOAD_URL="https://github.com/$REPO/releases/latest/download/$ASSET_NAME"
else
  DOWNLOAD_URL="https://github.com/$REPO/releases/download/$VERSION/$ASSET_NAME"
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "Mengunduh $DOWNLOAD_URL ..."
if command -v gh >/dev/null 2>&1; then
  if [ "$VERSION" = "latest" ]; then
    gh release download --repo "$REPO" --pattern "$ASSET_NAME" --dir "$TMP_DIR"
  else
    gh release download "$VERSION" --repo "$REPO" --pattern "$ASSET_NAME" --dir "$TMP_DIR"
  fi
else
  curl -fL "$DOWNLOAD_URL" -o "$TMP_DIR/$ASSET_NAME"
fi

tar -xzf "$TMP_DIR/$ASSET_NAME" -C "$TMP_DIR"
install -m 0755 "$TMP_DIR/diformat-dashboard" "$APP_DIR/diformat-dashboard.new"
mv -f "$APP_DIR/diformat-dashboard.new" "$APP_DIR/diformat-dashboard"

echo "Binary diperbarui di $APP_DIR/diformat-dashboard"

if command -v systemctl >/dev/null 2>&1; then
  if systemctl --user list-unit-files | grep -q "^${SERVICE_NAME}\.service"; then
    systemctl --user restart "$SERVICE_NAME"
    systemctl --user --no-pager status "$SERVICE_NAME" || true
  elif systemctl list-unit-files | grep -q "^${SERVICE_NAME}\.service"; then
    if [ "$(id -u)" -eq 0 ]; then
      systemctl restart "$SERVICE_NAME"
      systemctl --no-pager status "$SERVICE_NAME" || true
    else
      sudo systemctl restart "$SERVICE_NAME"
      sudo systemctl --no-pager status "$SERVICE_NAME" || true
    fi
  else
    echo "Catatan: unit systemd '$SERVICE_NAME.service' belum terdaftar. Jalankan manual atau pasang unit dari deploy/nest/."
  fi
fi

echo "Selesai! Cek health endpoint: curl -fsS http://127.0.0.1:\${PORT:-8080}/health"
