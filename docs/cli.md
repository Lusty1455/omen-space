# OMEN Space CLI (`omen-cli`)

`omen-cli` provides a fast, unprivileged terminal CLI and interactive dashboard backed by `omen-space-daemon` over D-Bus.

## Common Usage Examples

```bash
# Check the local board through the daemon, or look up an exact ID offline.
# Results reflect the built-in board database, not a live feature probe.
omen-cli compatibility
omen-cli compatibility 88F7

# Inspect live telemetry, profiles, battery limit, and MUX status
omen-cli system info

# Network telemetry, Network Booster controls & settings backup/restore
omen-cli system network
omen-cli system lag-reduction on
omen-cli system game-priority on
omen-cli system apps
omen-cli system app-limit firefox 50000 10000
omen-cli system dual-force on
omen-cli system export-settings ~/omen-backup.json
omen-cli system import-settings ~/omen-backup.json

# Launch an unprivileged game wrapped for Game Priority & app profiles
omen-cli game-run %command%

# Security posture, change history, privacy & alerts
omen-cli security status [--online] [--json]
omen-cli security history [-n N] [--json]
omen-cli security camera [on|off|status]
omen-cli security alerts [--usb on|off] [--listening on|off]

# Check upstream updates
omen-cli system check-update

# Switch performance profile (power-saver | balanced | performance), power sync, or GameMode
omen-cli power set-profile performance
omen-cli power system-sync on
omen-cli power gamemode on

# Get a read-only recommendation based on three live telemetry samples.
omen-cli power recommend

# Set BIOS GPU MUX mode (hardware-supported modes only: hybrid | discrete | advanced | integrated)
omen-cli power set-mux hybrid

# Fan mode or manual speed percentage
omen-cli fan auto
omen-cli fan max
omen-cli fan 75

# Keyboard lighting
omen-cli rgb static FF0033

# Toggle Quick HUD overlay
omen-cli overlay toggle

# Interactive TUI dashboard
omen-cli
```

Power history records only during `power record` and reads offline. It stores timestamped
intervals in `$XDG_STATE_HOME/omen-space/power-history.jsonl` (default
`~/.local/state/omen-space/power-history.jsonl`). Delete that file to clear history.
The report shows energy in Wh, average watts, and recorded time separately for
measured battery discharge and estimated system power. It excludes unavailable
or partial readings, intervals across source changes, and gaps longer than ten seconds.
The totals cover recorded intervals, so they do not represent wall-socket energy
or consumption while recording is stopped.


```bash
# Opt in to recording and summarize the completed intervals from the last 24 hours.
omen-cli power record --samples 60
omen-cli power history --hours 24
```
