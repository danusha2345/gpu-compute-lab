#!/usr/bin/env bash
# GCL6 v3.2.0 Safe Linux Installer & Native NVIDIA Rollback Script
# Installs gcl_kmd.ko + libcuda.so.1 + libnvcuvid.so.1 + libnvidia-encode.so.1 (and optional libnvidia-ml.so.1)
# without modifying system /usr/lib NVIDIA libraries.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

ACTION=""
DRY_RUN=0
DO_BUILD=0
TARGET_BDF=""
PEER_BDF=""
LIB_DIR="/opt/gcl6/lib"
BUILD_DIR_OVERRIDE=""
RESTORE_DRIVER=""
STATE_DIR="/var/lib/gcl6"
STATE_FILE="$STATE_DIR/state.env"

usage() {
    cat <<'EOF'
GCL6 v3.2.0 Linux Installer & Rollback

Usage:
  install_linux.sh (--install | --restore | --status) [OPTIONS]

Actions:
  --install                 Unbind vendor driver, load gcl_kmd.ko, stage user-mode .so libraries
  --restore, --uninstall    Unload gcl_kmd.ko and restore Native NVIDIA (or nouveau) driver
  --status                  Show GPU PCI bindings, kernel modules, /dev/gcl*, and staged libraries

Options:
  --dry-run                 Preview all actions without modifying kernel modules, sysfs, or files
  --build                   Build gcl_kmd.ko and user-mode .so libraries before installing
  --bdf <BDF>               Target specific NVIDIA PCI BDF (e.g. 0000:c1:00.0)
  --peer-bdf <BDF>          Optional peer NVIDIA PCI BDF for 2-GPU Direct BAR1 P2P
  --lib-dir <DIR>           Target staging directory for .so libraries (default: /opt/gcl6/lib)
  --build-dir <DIR>         Override directory searched for prebuilt .ko/.so artifacts
  --restore-driver <NAME>   Override driver module on --restore (nvidia or nouveau)
  -h, --help                Show this help message

Examples:
  bash scripts/install_linux.sh --status --dry-run
  bash scripts/install_linux.sh --install --dry-run
  sudo bash scripts/install_linux.sh --install
  sudo bash scripts/install_linux.sh --install --bdf 0000:c1:00.0 --peer-bdf 0000:c2:00.0
  sudo bash scripts/install_linux.sh --restore
EOF
}

log_info() { printf '[GCL6] %s\n' "$*"; }
log_ok()   { printf '[ OK ] %s\n' "$*"; }
log_warn() { printf '[WARN] %s\n' "$*" >&2; }
log_err()  { printf '[ERR ] %s\n' "$*" >&2; }

run_cmd() {
    if [[ "$DRY_RUN" -eq 1 ]]; then
        printf '[DRY-RUN] %s\n' "$*"
    else
        "$@"
    fi
}

require_root() {
    if [[ "$DRY_RUN" -eq 1 ]]; then
        return 0
    fi
    if [[ "$(id -u)" -ne 0 ]]; then
        log_err "This action requires root privileges. Re-run with sudo, or pass --dry-run to preview."
        exit 1
    fi
}

# Parse arguments
while [[ $# -gt 0 ]]; do
    case "$1" in
        --install)
            ACTION="install"
            shift
            ;;
        --restore|--uninstall)
            ACTION="restore"
            shift
            ;;
        --status)
            ACTION="status"
            shift
            ;;
        --dry-run)
            DRY_RUN=1
            shift
            ;;
        --build)
            DO_BUILD=1
            shift
            ;;
        --bdf)
            if [[ $# -lt 2 ]]; then log_err "--bdf requires an argument"; exit 1; fi
            TARGET_BDF="$2"
            shift 2
            ;;
        --peer-bdf)
            if [[ $# -lt 2 ]]; then log_err "--peer-bdf requires an argument"; exit 1; fi
            PEER_BDF="$2"
            shift 2
            ;;
        --lib-dir)
            if [[ $# -lt 2 ]]; then log_err "--lib-dir requires an argument"; exit 1; fi
            LIB_DIR="$2"
            shift 2
            ;;
        --build-dir)
            if [[ $# -lt 2 ]]; then log_err "--build-dir requires an argument"; exit 1; fi
            BUILD_DIR_OVERRIDE="$2"
            shift 2
            ;;
        --restore-driver)
            if [[ $# -lt 2 ]]; then log_err "--restore-driver requires an argument"; exit 1; fi
            RESTORE_DRIVER="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            log_err "Unknown option: $1"
            usage
            exit 1
            ;;
    esac
done

if [[ -z "$ACTION" ]]; then
    usage
    exit 1
fi

discover_nvidia_bdfs() {
    local dev vendor class_hex bdf
    for dev in /sys/bus/pci/devices/*; do
        [[ -d "$dev" ]] || continue
        [[ -f "$dev/vendor" && -f "$dev/class" ]] || continue
        vendor="$(cat "$dev/vendor" 2>/dev/null || true)"
        class_hex="$(cat "$dev/class" 2>/dev/null || true)"
        # Vendor 0x10de (NVIDIA) and Display/3D controller class 0x0300xx / 0x0302xx
        if [[ "$vendor" == "0x10de" && ( "$class_hex" == 0x0300* || "$class_hex" == 0x0302* ) ]]; then
            bdf="$(basename "$dev")"
            printf '%s\n' "$bdf"
        fi
    done
}

get_bound_driver() {
    local bdf="$1"
    local link="/sys/bus/pci/devices/$bdf/driver"
    if [[ -L "$link" ]]; then
        basename "$(readlink -f "$link")"
    else
        printf 'unbound'
    fi
}

find_artifact() {
    local filename="$1"
    shift
    local candidate
    if [[ -n "$BUILD_DIR_OVERRIDE" && -f "$BUILD_DIR_OVERRIDE/$filename" ]]; then
        printf '%s\n' "$BUILD_DIR_OVERRIDE/$filename"
        return 0
    fi
    for candidate in "$@"; do
        if [[ -f "$candidate" ]]; then
            printf '%s\n' "$candidate"
            return 0
        fi
    done
    return 1
}

find_kmd_ko() {
    find_artifact "gcl_kmd.ko" \
        "/tmp/gcl_kmd_build/gcl_kmd.ko" \
        "/mnt/epyc4tb/Temp/linux_build/gcl_kmd.ko" \
        "$REPO_ROOT/linux/kmd/gcl_kmd.ko"
}

find_libcuda() {
    find_artifact "libcuda.so.1" \
        "/tmp/gcl_libcuda_build/libcuda.so.1" \
        "/mnt/epyc4tb/Temp/linux_build/libcuda.so.1" \
        "$REPO_ROOT/linux/libcuda/libcuda.so.1"
}

find_libnvcuvid() {
    find_artifact "libnvcuvid.so.1" \
        "/tmp/gcl_libnvcuvid_build/libnvcuvid.so.1" \
        "/mnt/epyc4tb/Temp/linux_build/libnvcuvid.so.1" \
        "$REPO_ROOT/linux/libnvcuvid/libnvcuvid.so.1"
}

find_libnvenc() {
    find_artifact "libnvidia-encode.so.1" \
        "/tmp/gcl_libnvenc_build/libnvidia-encode.so.1" \
        "/mnt/epyc4tb/Temp/linux_build/libnvidia-encode.so.1" \
        "$REPO_ROOT/linux/libnvenc/libnvidia-encode.so.1"
}

find_libnvml() {
    find_artifact "libnvidia-ml.so.1" \
        "/tmp/gcl_libnvml_build/libnvidia-ml.so.1" \
        "/mnt/epyc4tb/Temp/linux_build/libnvidia-ml.so.1" \
        "$REPO_ROOT/linux/libnvml/libnvidia-ml.so.1"
}

show_status() {
    printf '\n=== GCL6 v3.2.0 Linux Driver Status ===\n'
    log_info "Kernel          : $(uname -r)"
    log_info "Repository root : $REPO_ROOT"
    log_info "Library dir     : $LIB_DIR"
    log_info "State file      : $STATE_FILE ($( [[ -f "$STATE_FILE" ]] && echo 'Present' || echo 'None' ))"

    printf '\n'
    log_info "Loaded GPU kernel modules:"
    if [[ -r /proc/modules ]]; then
        grep -E '^(gcl_kmd|gcl_xe_kmd|gcl_amd_kmd|nvidia|nouveau)\b' /proc/modules || log_info "  (none)"
    fi

    printf '\n'
    log_info "Discovered NVIDIA GPUs (VEN_10DE):"
    local bdf drv found=0
    while IFS= read -r bdf; do
        [[ -n "$bdf" ]] || continue
        found=1
        drv="$(get_bound_driver "$bdf")"
        printf '  %s  driver=%s\n' "$bdf" "$drv"
    done < <(discover_nvidia_bdfs)
    if [[ "$found" -eq 0 ]]; then
        log_warn "  No NVIDIA PCI display/3D devices found in /sys/bus/pci/devices."
    fi

    printf '\n'
    log_info "Device nodes (/dev/gcl*):"
    ls -la /dev/gcl* 2>/dev/null || log_info "  (none)"

    printf '\n'
    log_info "Artifact discovery:"
    local p
    for pair in \
        "gcl_kmd.ko:find_kmd_ko" \
        "libcuda.so.1:find_libcuda" \
        "libnvcuvid.so.1:find_libnvcuvid" \
        "libnvidia-encode.so.1:find_libnvenc" \
        "libnvidia-ml.so.1:find_libnvml"; do
        local label="${pair%%:*}"
        local fn="${pair##*:}"
        if p="$("$fn" 2>/dev/null)"; then
            log_ok "  $label -> $p"
        else
            log_warn "  $label -> not found"
        fi
    done

    printf '\n'
    log_info "Staged libraries in $LIB_DIR:"
    if [[ -d "$LIB_DIR" ]]; then
        ls -la "$LIB_DIR" || true
    else
        log_info "  (directory does not exist yet)"
    fi
    printf '\n'
}

build_all() {
    log_info "Building GCL6 Linux KMD and user-mode libraries..."
    run_cmd bash "$REPO_ROOT/linux/kmd/build.sh"
    run_cmd bash "$REPO_ROOT/linux/libcuda/build_libcuda.sh"
    if [[ -f "$REPO_ROOT/linux/libnvcuvid/build_libnvcuvid.sh" ]]; then
        run_cmd bash "$REPO_ROOT/linux/libnvcuvid/build_libnvcuvid.sh"
    fi
    if [[ -f "$REPO_ROOT/linux/libnvenc/build_libnvenc.sh" ]]; then
        run_cmd bash "$REPO_ROOT/linux/libnvenc/build_libnvenc.sh"
    fi
    if [[ -f "$REPO_ROOT/linux/libnvml/build_libnvml.sh" ]]; then
        run_cmd bash "$REPO_ROOT/linux/libnvml/build_libnvml.sh"
    fi
}

save_state() {
    local prev_driver="$1"
    local bdfs="$2"
    if [[ "$DRY_RUN" -eq 1 ]]; then
        log_info "[DRY-RUN] Would save rollback state to $STATE_FILE (PREV_DRIVER=$prev_driver, BDFS=$bdfs)"
        return 0
    fi
    mkdir -p "$STATE_DIR"
    cat > "$STATE_FILE" <<EOF
PREV_DRIVER="$prev_driver"
BDFS="$bdfs"
LIB_DIR="$LIB_DIR"
EOF
    log_ok "Saved rollback state to $STATE_FILE"
}

unbind_bdf() {
    local bdf="$1"
    local unbind_path="/sys/bus/pci/devices/$bdf/driver/unbind"
    if [[ -e "$unbind_path" ]]; then
        local drv
        drv="$(get_bound_driver "$bdf")"
        if [[ "$drv" == "gcl_kmd" ]]; then
            log_info "Device $bdf is already bound to gcl_kmd."
            return 0
        fi
        log_info "Unbinding $bdf from $drv..."
        if [[ "$DRY_RUN" -eq 1 ]]; then
            printf '[DRY-RUN] echo %s > %s\n' "$bdf" "$unbind_path"
        else
            printf '%s' "$bdf" > "$unbind_path"
        fi
    fi
}

stage_library() {
    local src="$1"
    local soname="$2"
    local linkname="$3"
    run_cmd cp -f "$src" "$LIB_DIR/$soname"
    run_cmd ln -sf "$soname" "$LIB_DIR/$linkname"
    log_ok "Staged $LIB_DIR/$soname (symlink: $linkname)"
}

do_install() {
    require_root

    if [[ "$DO_BUILD" -eq 1 ]]; then
        build_all
    fi

    local kmd_ko libcuda libnvcuvid libnvenc libnvml
    kmd_ko="$(find_kmd_ko || true)"
    libcuda="$(find_libcuda || true)"
    libnvcuvid="$(find_libnvcuvid || true)"
    libnvenc="$(find_libnvenc || true)"
    libnvml="$(find_libnvml || true)"

    if [[ -z "$kmd_ko" ]]; then
        log_err "gcl_kmd.ko not found. Build it with 'bash linux/kmd/build.sh' or pass --build / --build-dir."
        if [[ "$DRY_RUN" -eq 0 ]]; then exit 1; fi
        kmd_ko="/tmp/gcl_kmd_build/gcl_kmd.ko"
    fi
    if [[ -z "$libcuda" ]]; then
        log_err "libcuda.so.1 not found. Build it with 'bash linux/libcuda/build_libcuda.sh' or pass --build."
        if [[ "$DRY_RUN" -eq 0 ]]; then exit 1; fi
        libcuda="/tmp/gcl_libcuda_build/libcuda.so.1"
    fi

    # Detect previous vendor driver for safe rollback
    local prev_driver="nvidia"
    if [[ -r /proc/modules ]] && grep -q '^nouveau\b' /proc/modules; then
        prev_driver="nouveau"
    fi

    local target_list=""
    if [[ -n "$TARGET_BDF" ]]; then
        target_list="$TARGET_BDF"
        if [[ -n "$PEER_BDF" ]]; then
            target_list="$target_list $PEER_BDF"
        fi
    else
        target_list="$(discover_nvidia_bdfs | tr '\n' ' ' | sed 's/ *$//')"
    fi

    save_state "$prev_driver" "$target_list"

    # Unload existing gcl_kmd if reloading
    if [[ -r /proc/modules ]] && grep -q '^gcl_kmd\b' /proc/modules; then
        log_info "Unloading existing gcl_kmd module..."
        run_cmd rmmod gcl_kmd
    fi

    # Unbind vendor driver
    if [[ -n "$TARGET_BDF" ]]; then
        unbind_bdf "$TARGET_BDF"
        if [[ -n "$PEER_BDF" ]]; then
            unbind_bdf "$PEER_BDF"
        fi
    else
        for mod in nvidia_drm nvidia_modeset nvidia_uvm nvidia nouveau; do
            if [[ -r /proc/modules ]] && grep -q "^${mod}\b" /proc/modules; then
                log_info "Unloading vendor module $mod..."
                run_cmd rmmod "$mod" || true
            fi
        done
        local bdf
        for bdf in $target_list; do
            unbind_bdf "$bdf"
        done
    fi

    # Load gcl_kmd.ko
    local insmod_args=()
    if [[ -n "$TARGET_BDF" ]]; then
        insmod_args+=("bdf=$TARGET_BDF")
    fi
    if [[ -n "$PEER_BDF" ]]; then
        insmod_args+=("peer_bdf=$PEER_BDF")
    fi

    log_info "Loading $kmd_ko ${insmod_args[*]:-}"
    run_cmd insmod "$kmd_ko" "${insmod_args[@]}"

    if [[ "$DRY_RUN" -eq 1 ]]; then
        printf '[DRY-RUN] chmod 666 /dev/gcl*\n'
    elif compgen -G "/dev/gcl*" >/dev/null 2>&1; then
        chmod 666 /dev/gcl*
        log_ok "Device nodes ready: $(ls /dev/gcl* | tr '\n' ' ')"
    else
        log_warn "No /dev/gcl* device nodes appeared yet; inspect 'dmesg | grep -i gcl_kmd'."
    fi

    # Stage user-mode shared libraries
    run_cmd mkdir -p "$LIB_DIR"
    stage_library "$libcuda" "libcuda.so.1" "libcuda.so"

    if [[ -n "$libnvcuvid" ]]; then
        stage_library "$libnvcuvid" "libnvcuvid.so.1" "libnvcuvid.so"
    else
        log_warn "libnvcuvid.so.1 not found (skipping; build with linux/libnvcuvid/build_libnvcuvid.sh)"
    fi

    if [[ -n "$libnvenc" ]]; then
        stage_library "$libnvenc" "libnvidia-encode.so.1" "libnvidia-encode.so"
    else
        log_warn "libnvidia-encode.so.1 not found (skipping; build with linux/libnvenc/build_libnvenc.sh)"
    fi

    if [[ -n "$libnvml" ]]; then
        stage_library "$libnvml" "libnvidia-ml.so.1" "libnvidia-ml.so"
    fi

    local env_file
    env_file="$(dirname "$LIB_DIR")/env.sh"
    if [[ "$DRY_RUN" -eq 1 ]]; then
        log_info "[DRY-RUN] Would write environment helper: $env_file"
    else
        cat > "$env_file" <<EOF
# Source this file to run CUDA/NVDEC/NVENC/NVML applications against GCL6 v3.2.0
export LD_LIBRARY_PATH="$LIB_DIR:\${LD_LIBRARY_PATH:-}"
EOF
        log_ok "Wrote environment helper: $env_file"
    fi

    log_ok "GCL6 Linux installation complete. Run: source $env_file"
}

do_restore() {
    require_root

    local saved_driver=""
    local saved_bdfs=""
    if [[ -f "$STATE_FILE" ]]; then
        # shellcheck disable=SC1090
        source "$STATE_FILE" || true
        saved_driver="${PREV_DRIVER:-}"
        saved_bdfs="${BDFS:-}"
    fi

    local target_driver="${RESTORE_DRIVER:-${saved_driver:-nvidia}}"
    log_info "Restoring native Linux GPU driver: $target_driver"

    if [[ -r /proc/modules ]] && grep -q '^gcl_kmd\b' /proc/modules; then
        log_info "Unloading gcl_kmd..."
        run_cmd rmmod gcl_kmd
    else
        log_info "gcl_kmd is not currently loaded."
    fi

    if [[ "$target_driver" == "nvidia" ]]; then
        run_cmd modprobe nvidia
        run_cmd modprobe nvidia_uvm || true
        run_cmd modprobe nvidia_modeset || true
        run_cmd modprobe nvidia_drm || true
    else
        run_cmd modprobe "$target_driver"
    fi

    # Rebind any unbound saved BDFs if needed
    local bdf
    for bdf in $saved_bdfs; do
        if [[ -d "/sys/bus/pci/devices/$bdf" && ! -L "/sys/bus/pci/devices/$bdf/driver" ]]; then
            local bind_path="/sys/bus/pci/drivers/$target_driver/bind"
            if [[ -e "$bind_path" ]]; then
                log_info "Rebinding $bdf to $target_driver..."
                if [[ "$DRY_RUN" -eq 1 ]]; then
                    printf '[DRY-RUN] echo %s > %s\n' "$bdf" "$bind_path"
                else
                    printf '%s' "$bdf" > "$bind_path" || true
                fi
            fi
        fi
    done

    log_ok "Native Linux GPU driver ($target_driver) restored."
}

case "$ACTION" in
    status)  show_status ;;
    install) do_install ;;
    restore) do_restore ;;
esac
