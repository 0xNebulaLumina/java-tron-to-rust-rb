#!/bin/bash

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(dirname "$SCRIPT_DIR")"
RUST_TRON_DIR="$PROJECT_DIR/rust-tron"
PID_FILE="$RUST_TRON_DIR/tron-node.pid"

if [ ! -f "$PID_FILE" ]; then
    echo "PID file not found. tron-node may not be running."
    # Try to find and kill any running tron-node process
    PIDS=$(pgrep -f "tron-node" 2>/dev/null || true)
    if [ -n "$PIDS" ]; then
        echo "Found running tron-node process(es): $PIDS"
        read -p "Kill them? [y/N] " -n 1 -r
        echo
        if [[ $REPLY =~ ^[Yy]$ ]]; then
            pkill -f "tron-node" || true
            echo "Killed."
        fi
    fi
    exit 0
fi

PID=$(cat "$PID_FILE")

if kill -0 "$PID" 2>/dev/null; then
    echo "Stopping tron-node (PID: $PID)..."
    kill "$PID"

    # Wait for graceful shutdown
    for i in {1..10}; do
        if ! kill -0 "$PID" 2>/dev/null; then
            break
        fi
        sleep 1
    done

    # Force kill if still running
    if kill -0 "$PID" 2>/dev/null; then
        echo "Process didn't stop gracefully, force killing..."
        kill -9 "$PID" 2>/dev/null || true
    fi

    rm -f "$PID_FILE"
    echo "tron-node stopped."
else
    echo "tron-node is not running (stale PID file)."
    rm -f "$PID_FILE"
fi
