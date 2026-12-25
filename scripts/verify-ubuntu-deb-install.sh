#!/usr/bin/env bash
# Verify clean .deb installation, shared-library resolution, desktop launch,
# and clean removal on Ubuntu 22.04 LTS x64 without deleting user library data.
set -euo pipefail

if [[ "$(uname -s)" != "Linux" ]]; then
  echo "verify-ubuntu-deb-install.sh must run on Ubuntu 22.04 Linux" >&2
  exit 1
fi

if [[ -r /etc/os-release ]]; then
  # shellcheck disable=SC1091
  source /etc/os-release
else
  echo "Missing /etc/os-release; cannot verify Ubuntu 22.04" >&2
  exit 1
fi

if [[ "${ID:-}" != "ubuntu" || "${VERSION_ID:-}" != "22.04" ]]; then
  echo "Unsupported Linux target: expected Ubuntu 22.04, found ${PRETTY_NAME:-unknown}" >&2
  exit 1
fi

DEB_ARCH="$(dpkg --print-architecture)"
if [[ "$DEB_ARCH" != "amd64" ]]; then
  echo "Unsupported Ubuntu architecture for .deb install verification: expected amd64, found $DEB_ARCH" >&2
  exit 1
fi

DEB_PATH="${1:-}"
if [[ -z "$DEB_PATH" ]]; then
  DEB_PATH="$(find src-tauri/target/x86_64-unknown-linux-gnu/release/bundle/deb -maxdepth 1 -name '*.deb' | head -n 1)"
fi

if [[ -z "$DEB_PATH" || ! -f "$DEB_PATH" ]]; then
  echo "Debian package not found: ${DEB_PATH:-<none>}" >&2
  exit 1
fi

# apt-get requires an absolute or ./-prefixed path to install a local .deb file
# rather than interpreting the argument as a repository package name.
DEB_PATH="$(realpath "$DEB_PATH")"

echo "Installing candidate package: $DEB_PATH"
sudo apt-get update
sudo apt-get install -y "$DEB_PATH"

cleanup() {
  if dpkg -s sculpt >/dev/null 2>&1; then
    sudo apt-get remove -y sculpt >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT

test -x /usr/bin/sculpt

MISSING_LIBS="$(ldd /usr/bin/sculpt | grep 'not found' || true)"
if [[ -n "$MISSING_LIBS" ]]; then
  echo "Unresolved shared library dependencies for /usr/bin/sculpt:" >&2
  echo "$MISSING_LIBS" >&2
  exit 1
fi

DESKTOP_ENTRY="$(find /usr/share/applications -maxdepth 1 -iname '*sculpt*.desktop' | head -n 1)"
if [[ -z "$DESKTOP_ENTRY" ]]; then
  echo "Missing .desktop entry under /usr/share/applications" >&2
  exit 1
fi

ICON_COUNT="$(find /usr/share/icons/hicolor -type f -iname '*sculpt*.png' | wc -l)"
if [[ "$ICON_COUNT" -lt 1 ]]; then
  echo "Missing hicolor PNG icon(s) under /usr/share/icons/hicolor" >&2
  exit 1
fi

LIB_RESOURCE_WORKER="$(find /usr/lib/Sculpt /usr/lib -path '*/backend/worker.py' 2>/dev/null | head -n 1 || true)"
if [[ -z "$LIB_RESOURCE_WORKER" ]]; then
  echo "Missing packaged backend/worker.py under /usr/lib" >&2
  exit 1
fi

SMOKE_TMP="$(mktemp -d)"
APP_PID=""
stop_app() {
  if [[ -n "$APP_PID" ]]; then
    kill -TERM -- "-$APP_PID" >/dev/null 2>&1 || kill -TERM "$APP_PID" >/dev/null 2>&1 || true
    for _ in $(seq 1 20); do
      if ! kill -0 "$APP_PID" >/dev/null 2>&1; then
        break
      fi
      sleep 0.1
    done
    kill -KILL -- "-$APP_PID" >/dev/null 2>&1 || kill -KILL "$APP_PID" >/dev/null 2>&1 || true
    wait "$APP_PID" >/dev/null 2>&1 || true
    APP_PID=""
  fi
}
cleanup_smoke_tmp() {
  if [[ -z "${SMOKE_TMP:-}" ]]; then
    return 0
  fi
  local doc_mount="${XDG_RUNTIME_DIR:-$SMOKE_TMP/runtime}/doc"
  if [[ -d "$doc_mount" ]]; then
    # GTK/WebKitGTK may D-Bus-activate xdg-document-portal, leaving a FUSE mount at
    # $XDG_RUNTIME_DIR/doc that makes `rm -rf` fail with "Is a directory".
    fusermount3 -u "$doc_mount" >/dev/null 2>&1 \
      || fusermount -u "$doc_mount" >/dev/null 2>&1 \
      || fusermount3 -uz "$doc_mount" >/dev/null 2>&1 \
      || fusermount -uz "$doc_mount" >/dev/null 2>&1 \
      || umount -l "$doc_mount" >/dev/null 2>&1 \
      || true
  fi
  if ! rm -rf "$SMOKE_TMP" 2>/dev/null; then
    sleep 0.2
    if [[ -d "$doc_mount" ]]; then
      fusermount3 -uz "$doc_mount" >/dev/null 2>&1 \
        || fusermount -uz "$doc_mount" >/dev/null 2>&1 \
        || umount -l "$doc_mount" >/dev/null 2>&1 \
        || true
    fi
    rm -rf "$SMOKE_TMP" || echo "Warning: could not fully remove temporary directory $SMOKE_TMP" >&2
  fi
}
trap 'stop_app; cleanup_smoke_tmp; cleanup' EXIT
export XDG_DATA_HOME="$SMOKE_TMP/xdg-data"
export XDG_RUNTIME_DIR="$SMOKE_TMP/runtime"
export SCULPT_LOG_DIR="$SMOKE_TMP/logs"
mkdir -p "$XDG_DATA_HOME/com.sculpt.desktop/library" "$XDG_RUNTIME_DIR" "$SCULPT_LOG_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
printf '{"version":2,"sources":[],"jobs":[]}\n' > "$XDG_DATA_HOME/com.sculpt.desktop/library/library.json"

LAUNCH_CMD=(/usr/bin/sculpt)
if [[ -z "${DISPLAY:-}" && -z "${WAYLAND_DISPLAY:-}" ]]; then
  if command -v xvfb-run >/dev/null 2>&1; then
    LAUNCH_CMD=(xvfb-run -a -s "-screen 0 1440x940x24" /usr/bin/sculpt)
  else
    echo "No DISPLAY/WAYLAND_DISPLAY and xvfb-run is not installed; cannot run launch smoke check" >&2
    exit 1
  fi
fi

if [[ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ]] && command -v dbus-run-session >/dev/null 2>&1; then
  LAUNCH_CMD=(dbus-run-session -- "${LAUNCH_CMD[@]}")
fi

# In headless CI/VM Xvfb environments, force software rendering and isolate X11/D-Bus/a11y
# so GTK/WebKitGTK does not stall on missing GPU render nodes or user session buses.
# Launch in a dedicated session so teardown terminates dbus-run-session, xvfb-run, and children.
LAUNCH_ENV=(
  "GDK_BACKEND=${GDK_BACKEND:-x11}"
  "GTK_A11Y=${GTK_A11Y:-none}"
  "LIBGL_ALWAYS_SOFTWARE=${LIBGL_ALWAYS_SOFTWARE:-1}"
  "WEBKIT_DISABLE_COMPOSITING_MODE=${WEBKIT_DISABLE_COMPOSITING_MODE:-1}"
  "WEBKIT_DISABLE_DMABUF_RENDERER=${WEBKIT_DISABLE_DMABUF_RENDERER:-1}"
  "NO_AT_BRIDGE=1"
)
STDOUT_LOG="$SMOKE_TMP/stdout.log"
STDERR_LOG="$SMOKE_TMP/stderr.log"
if command -v setsid >/dev/null 2>&1; then
  env "${LAUNCH_ENV[@]}" setsid "${LAUNCH_CMD[@]}" >"$STDOUT_LOG" 2>"$STDERR_LOG" &
else
  env "${LAUNCH_ENV[@]}" "${LAUNCH_CMD[@]}" >"$STDOUT_LOG" 2>"$STDERR_LOG" &
fi
APP_PID=$!

LOG_FILE="$SCULPT_LOG_DIR/sculpt.log"
STARTED=0
# Wait up to 45 s (past the default 25 s GDBus timeout) for WebKitGTK + HostLogger startup.
for _ in $(seq 1 180); do
  if [[ -f "$LOG_FILE" ]] && grep -q "starting on linux" "$LOG_FILE"; then
    STARTED=1
    break
  fi
  if ! kill -0 "$APP_PID" >/dev/null 2>&1; then
    wait "$APP_PID" || LAUNCH_EXIT=$?
    APP_PID=""
    echo "Sculpt exited unexpectedly during launch smoke check (exit=${LAUNCH_EXIT:-0})" >&2
    if [[ -s "$STDOUT_LOG" ]]; then
      echo "--- stdout.log ---" >&2
      cat "$STDOUT_LOG" >&2 || true
    fi
    if [[ -s "$STDERR_LOG" ]]; then
      echo "--- stderr.log ---" >&2
      cat "$STDERR_LOG" >&2 || true
    fi
    exit 1
  fi
  sleep 0.25
done

if [[ "$STARTED" != "1" ]]; then
  echo "Expected startup lifecycle entry in $LOG_FILE" >&2
  echo "--- Live processes before teardown ---" >&2
  ps -ef | grep -E 'sculpt|Xvfb|xvfb-run|dbus-run-session|WebKit' | grep -v grep >&2 || true
  if [[ -f "$LOG_FILE" ]]; then
    echo "--- sculpt.log ---" >&2
    cat "$LOG_FILE" >&2 || true
  else
    echo "Log file was not created under $SCULPT_LOG_DIR" >&2
    ls -la "$SCULPT_LOG_DIR" >&2 || true
    find "$XDG_DATA_HOME" -maxdepth 4 -ls >&2 || true
  fi
  if [[ -s "$STDOUT_LOG" ]]; then
    echo "--- stdout.log ---" >&2
    cat "$STDOUT_LOG" >&2 || true
  fi
  if [[ -s "$STDERR_LOG" ]]; then
    echo "--- stderr.log ---" >&2
    cat "$STDERR_LOG" >&2 || true
  fi
  stop_app
  exit 1
fi

stop_app

sudo apt-get remove -y sculpt
if [[ -e /usr/bin/sculpt ]]; then
  echo "/usr/bin/sculpt still exists after package removal" >&2
  exit 1
fi

if [[ ! -f "$XDG_DATA_HOME/com.sculpt.desktop/library/library.json" ]]; then
  echo "Package removal deleted user library data" >&2
  exit 1
fi

echo "Ubuntu 22.04 .deb install, launch smoke check, and clean removal passed."
