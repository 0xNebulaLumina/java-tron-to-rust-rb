#!/bin/bash
set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(dirname "$SCRIPT_DIR")"
RUST_TRON_DIR="$PROJECT_DIR/rust-tron"
PID_FILE="$RUST_TRON_DIR/tron-node.pid"
LOG_FILE="$RUST_TRON_DIR/rust.log"

# Check if already running
if [ -f "$PID_FILE" ]; then
    PID=$(cat "$PID_FILE")
    if kill -0 "$PID" 2>/dev/null; then
        echo "tron-node is already running (PID: $PID)"
        echo "Use scripts/stop.sh to stop it first"
        exit 1
    else
        rm -f "$PID_FILE"
    fi
fi

# Build
echo "Building rust-tron..."
cd "$RUST_TRON_DIR"
cargo build
cd "$PROJECT_DIR"

# Start
echo "Starting tron-node..."
RUST_LOG=debug nohup "$RUST_TRON_DIR/target/debug/tron-node" --config "$RUST_TRON_DIR/config.toml" --log-level debug > "$LOG_FILE" 2>&1 &
echo $! > "$PID_FILE"

echo "tron-node started (PID: $(cat "$PID_FILE"))"
echo "Log file: $LOG_FILE"
echo ""

# Follow logs
tail -f "$LOG_FILE"
