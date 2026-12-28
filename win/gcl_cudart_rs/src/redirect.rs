//! `#![no_std]` DLL-redirect target classification, path assembly, PE/IAT
//! name matching, and Win64 prologue instruction length decoding for
//! `gcl_redirect.dll`.

use core::ffi::c_char;

pub const GCL_REDIR_NONE: u32 = 0;
pub const GCL_REDIR_NVCUDA: u32 = 1;
pub const GCL_REDIR_NVENC: u32 = 2;
pub const GCL_REDIR_NVCUVID: u32 = 3;
pub const GCL_REDIR_NVML: u32 = 4;
pub const GCL_REDIR_CUDART: u32 = 5;
pub const GCL_REDIR_NVAPI64: u32 = 6;
pub const GCL_REDIR_GL_ICD: u32 = 7;
pub const GCL_REDIR_VK_ICD: u32 = 8;

/// Opt-in redirection flag for `opengl32.dll` -> `gcl_gl_icd.dll` (`GCL6_GL_ICD=1`).
pub const GCL_REDIR_FLAG_GL_ICD: u32 = 1 << 0;
/// Opt-in redirection flag for `vulkan-1.dll` -> `gcl_vk_icd.dll` (`GCL6_VK_ICD=1`).
pub const GCL_REDIR_FLAG_VK_ICD: u32 = 1 << 1;

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DllTarget {
    None = GCL_REDIR_NONE,
    Nvcuda = GCL_REDIR_NVCUDA,
    Nvenc = GCL_REDIR_NVENC,
    Nvcuvid = GCL_REDIR_NVCUVID,
    Nvml = GCL_REDIR_NVML,
    Cudart = GCL_REDIR_CUDART,
    Nvapi64 = GCL_REDIR_NVAPI64,
    GlIcd = GCL_REDIR_GL_ICD,
    VkIcd = GCL_REDIR_VK_ICD,
}

impl DllTarget {
    pub const fn from_u32(v: u32) -> Self {
        match v {
            GCL_REDIR_NVCUDA => Self::Nvcuda,
            GCL_REDIR_NVENC => Self::Nvenc,
            GCL_REDIR_NVCUVID => Self::Nvcuvid,
            GCL_REDIR_NVML => Self::Nvml,
            GCL_REDIR_CUDART => Self::Cudart,
            GCL_REDIR_NVAPI64 => Self::Nvapi64,
            GCL_REDIR_GL_ICD => Self::GlIcd,
            GCL_REDIR_VK_ICD => Self::VkIcd,
            _ => Self::None,
        }
    }
}

/// Returns `true` only when an opt-in environment variable value is strictly `"1"`.
pub fn env_opt_in_enabled(val: &[u8]) -> bool {
    val == b"1"
}

const MAX_SCAN_LEN: usize = 32_768;

#[inline]
fn ascii_lower(b: u8) -> u8 {
    if b.is_ascii_uppercase() {
        b + 32
    } else {
        b
    }
}

#[inline]
fn utf16_lower_ascii(c: u16) -> u16 {
    if (b'A' as u16..=b'Z' as u16).contains(&c) {
        c + 32
    } else {
        c
    }
}

/// Case-insensitive ASCII byte-slice equality.
pub fn ascii_eq_ignore_case(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if ascii_lower(a[i]) != ascii_lower(b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Case-insensitive UTF-16LE vs ASCII byte-slice equality.
pub fn utf16_eq_ascii_ignore_case(a: &[u16], ascii_b: &[u8]) -> bool {
    if a.len() != ascii_b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        let cu = a[i];
        if cu > 0x7F || ascii_lower(cu as u8) != ascii_lower(ascii_b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Case-insensitive UTF-16LE equality (ASCII case folding).
pub fn utf16_eq_ignore_case(a: &[u16], b: &[u16]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if utf16_lower_ascii(a[i]) != utf16_lower_ascii(b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Extract the filename component after the last `\` or `/` in an ASCII path.
pub fn basename_ascii(path: &[u8]) -> &[u8] {
    let mut last_sep = None;
    let mut i = 0;
    while i < path.len() {
        if path[i] == b'\\' || path[i] == b'/' {
            last_sep = Some(i);
        }
        i += 1;
    }
    match last_sep {
        Some(idx) => &path[idx + 1..],
        None => path,
    }
}

/// Extract the filename component after the last `\` or `/` in a UTF-16LE path.
pub fn basename_utf16(path: &[u16]) -> &[u16] {
    let mut last_sep = None;
    let mut i = 0;
    while i < path.len() {
        if path[i] == b'\\' as u16 || path[i] == b'/' as u16 {
            last_sep = Some(i);
        }
        i += 1;
    }
    match last_sep {
        Some(idx) => &path[idx + 1..],
        None => path,
    }
}

/// Extract the directory prefix before the last `\` or `/` in a UTF-16LE path.
/// Preserves a single leading separator if the path is rooted at index 0.
pub fn dirname_utf16(path: &[u16]) -> &[u16] {
    let mut last_sep = None;
    let mut i = 0;
    while i < path.len() {
        if path[i] == b'\\' as u16 || path[i] == b'/' as u16 {
            last_sep = Some(i);
        }
        i += 1;
    }
    match last_sep {
        Some(0) => &path[..=0],
        Some(idx) => &path[..idx],
        None => &[],
    }
}

fn is_cudart64_ascii(base: &[u8]) -> bool {
    let stem = if base.len() >= 4 && ascii_eq_ignore_case(&base[base.len() - 4..], b".dll") {
        &base[..base.len() - 4]
    } else {
        base
    };
    const PREFIX: &[u8] = b"cudart64_";
    if stem.len() <= PREFIX.len() || !ascii_eq_ignore_case(&stem[..PREFIX.len()], PREFIX) {
        return false;
    }
    let rest = &stem[PREFIX.len()..];
    if !rest[0].is_ascii_digit() {
        return false;
    }
    let mut i = 0;
    while i < rest.len() {
        let b = rest[i];
        if !(b.is_ascii_alphanumeric() || b == b'_' || b == b'.') {
            return false;
        }
        i += 1;
    }
    true
}

fn is_cudart64_utf16(base: &[u16]) -> bool {
    let stem = if base.len() >= 4 && utf16_eq_ascii_ignore_case(&base[base.len() - 4..], b".dll") {
        &base[..base.len() - 4]
    } else {
        base
    };
    const PREFIX: &[u8] = b"cudart64_";
    if stem.len() <= PREFIX.len() || !utf16_eq_ascii_ignore_case(&stem[..PREFIX.len()], PREFIX) {
        return false;
    }
    let rest = &stem[PREFIX.len()..];
    if rest[0] > 0x7F || !(rest[0] as u8).is_ascii_digit() {
        return false;
    }
    let mut i = 0;
    while i < rest.len() {
        let cu = rest[i];
        if cu > 0x7F {
            return false;
        }
        let b = cu as u8;
        if !(b.is_ascii_alphanumeric() || b == b'_' || b == b'.') {
            return false;
        }
        i += 1;
    }
    true
}

/// Classify an ASCII DLL path or module name into a `GCL_REDIR_*` target ID.
///
/// Opt-in ICD targets (`opengl32.dll`, `vulkan-1.dll`) are left untouched (`GCL_REDIR_NONE`)
/// unless enabled via `classify_dll_ascii_with_flags`.
pub fn classify_dll_ascii(path: &[u8]) -> u32 {
    classify_dll_ascii_with_flags(path, 0)
}

/// Classify an ASCII DLL path or module name with opt-in `GCL_REDIR_FLAG_*` bitmask.
pub fn classify_dll_ascii_with_flags(path: &[u8], flags: u32) -> u32 {
    let base = basename_ascii(path);
    if base.is_empty() {
        return GCL_REDIR_NONE;
    }
    if ascii_eq_ignore_case(base, b"nvcuda.dll") || ascii_eq_ignore_case(base, b"nvcuda") {
        return GCL_REDIR_NVCUDA;
    }
    if ascii_eq_ignore_case(base, b"nvEncodeAPI64.dll")
        || ascii_eq_ignore_case(base, b"nvEncodeAPI64")
    {
        return GCL_REDIR_NVENC;
    }
    if ascii_eq_ignore_case(base, b"nvcuvid.dll") || ascii_eq_ignore_case(base, b"nvcuvid") {
        return GCL_REDIR_NVCUVID;
    }
    if ascii_eq_ignore_case(base, b"nvml.dll") || ascii_eq_ignore_case(base, b"nvml") {
        return GCL_REDIR_NVML;
    }
    if ascii_eq_ignore_case(base, b"nvapi64.dll") || ascii_eq_ignore_case(base, b"nvapi64") {
        return GCL_REDIR_NVAPI64;
    }
    if is_cudart64_ascii(base) {
        return GCL_REDIR_CUDART;
    }
    if (flags & GCL_REDIR_FLAG_GL_ICD) != 0
        && (ascii_eq_ignore_case(base, b"opengl32.dll") || ascii_eq_ignore_case(base, b"opengl32"))
    {
        return GCL_REDIR_GL_ICD;
    }
    if (flags & GCL_REDIR_FLAG_VK_ICD) != 0
        && (ascii_eq_ignore_case(base, b"vulkan-1.dll") || ascii_eq_ignore_case(base, b"vulkan-1"))
    {
        return GCL_REDIR_VK_ICD;
    }
    GCL_REDIR_NONE
}

/// Classify a UTF-16LE DLL path or module name into a `GCL_REDIR_*` target ID.
///
/// Opt-in ICD targets (`opengl32.dll`, `vulkan-1.dll`) are left untouched (`GCL_REDIR_NONE`)
/// unless enabled via `classify_dll_utf16_with_flags`.
pub fn classify_dll_utf16(path: &[u16]) -> u32 {
    classify_dll_utf16_with_flags(path, 0)
}

/// Classify a UTF-16LE DLL path or module name with opt-in `GCL_REDIR_FLAG_*` bitmask.
pub fn classify_dll_utf16_with_flags(path: &[u16], flags: u32) -> u32 {
    let base = basename_utf16(path);
    if base.is_empty() {
        return GCL_REDIR_NONE;
    }
    if utf16_eq_ascii_ignore_case(base, b"nvcuda.dll")
        || utf16_eq_ascii_ignore_case(base, b"nvcuda")
    {
        return GCL_REDIR_NVCUDA;
    }
    if utf16_eq_ascii_ignore_case(base, b"nvEncodeAPI64.dll")
        || utf16_eq_ascii_ignore_case(base, b"nvEncodeAPI64")
    {
        return GCL_REDIR_NVENC;
    }
    if utf16_eq_ascii_ignore_case(base, b"nvcuvid.dll")
        || utf16_eq_ascii_ignore_case(base, b"nvcuvid")
    {
        return GCL_REDIR_NVCUVID;
    }
    if utf16_eq_ascii_ignore_case(base, b"nvml.dll") || utf16_eq_ascii_ignore_case(base, b"nvml") {
        return GCL_REDIR_NVML;
    }
    if utf16_eq_ascii_ignore_case(base, b"nvapi64.dll")
        || utf16_eq_ascii_ignore_case(base, b"nvapi64")
    {
        return GCL_REDIR_NVAPI64;
    }
    if is_cudart64_utf16(base) {
        return GCL_REDIR_CUDART;
    }
    if (flags & GCL_REDIR_FLAG_GL_ICD) != 0
        && (utf16_eq_ascii_ignore_case(base, b"opengl32.dll")
            || utf16_eq_ascii_ignore_case(base, b"opengl32"))
    {
        return GCL_REDIR_GL_ICD;
    }
    if (flags & GCL_REDIR_FLAG_VK_ICD) != 0
        && (utf16_eq_ascii_ignore_case(base, b"vulkan-1.dll")
            || utf16_eq_ascii_ignore_case(base, b"vulkan-1"))
    {
        return GCL_REDIR_VK_ICD;
    }
    GCL_REDIR_NONE
}

/// Match an ASCII path's basename against either `name_a` or `name_b` (case-insensitive).
pub fn match_dll_ascii(path: &[u8], name_a: &[u8], name_b: &[u8]) -> bool {
    let base = basename_ascii(path);
    ascii_eq_ignore_case(base, name_a) || ascii_eq_ignore_case(base, name_b)
}

/// Match a UTF-16LE path's basename against either `name_a` or `name_b` (case-insensitive).
pub fn match_dll_utf16(path: &[u16], name_a: &[u16], name_b: &[u16]) -> bool {
    let base = basename_utf16(path);
    utf16_eq_ignore_case(base, name_a) || utf16_eq_ignore_case(base, name_b)
}

/// Return the canonical redirected DLL filename for a `GCL_REDIR_*` target.
pub fn target_dll_name_ascii(target: u32) -> Option<&'static [u8]> {
    match target {
        GCL_REDIR_NVCUDA => Some(b"nvcuda.dll"),
        GCL_REDIR_NVENC => Some(b"nvEncodeAPI64.dll"),
        GCL_REDIR_NVCUVID => Some(b"nvcuvid.dll"),
        GCL_REDIR_NVML => Some(b"nvml.dll"),
        GCL_REDIR_CUDART => Some(b"gcl_cudart.dll"),
        GCL_REDIR_NVAPI64 => Some(b"nvapi64.dll"),
        GCL_REDIR_GL_ICD => Some(b"gcl_gl_icd.dll"),
        GCL_REDIR_VK_ICD => Some(b"gcl_vk_icd.dll"),
        _ => None,
    }
}

/// Assemble `dir + "\\" + target_dll` into `out` as a NUL-terminated UTF-16LE string.
///
/// Returns the number of UTF-16 code units written (excluding the NUL terminator),
/// or `0` if `target` is invalid or `out` is too small (never overflowing `out`).
pub fn build_redirect_path_utf16(dir: &[u16], target: u32, out: &mut [u16]) -> usize {
    if out.is_empty() {
        return 0;
    }
    let Some(dll_name) = target_dll_name_ascii(target) else {
        out[0] = 0;
        return 0;
    };
    let need_sep = !dir.is_empty()
        && dir[dir.len() - 1] != b'\\' as u16
        && dir[dir.len() - 1] != b'/' as u16;
    let sep_len = usize::from(need_sep);
    let total = match dir.len().checked_add(sep_len).and_then(|n| n.checked_add(dll_name.len())) {
        Some(n) => n,
        None => {
            out[0] = 0;
            return 0;
        }
    };
    if total + 1 > out.len() {
        out[0] = 0;
        return 0;
    }
    let mut pos = 0;
    let mut i = 0;
    while i < dir.len() {
        out[pos] = dir[i];
        pos += 1;
        i += 1;
    }
    if need_sep {
        out[pos] = b'\\' as u16;
        pos += 1;
    }
    let mut j = 0;
    while j < dll_name.len() {
        out[pos] = dll_name[j] as u16;
        pos += 1;
        j += 1;
    }
    out[pos] = 0;
    pos
}

/// Derive the directory from `module_path` and assemble the redirected DLL path.
pub fn build_redirect_path_from_module_utf16(
    module_path: &[u16],
    target: u32,
    out: &mut [u16],
) -> usize {
    let dir = dirname_utf16(module_path);
    build_redirect_path_utf16(dir, target, out)
}

/// Case-insensitive PE IAT import descriptor DLL name match.
pub fn iat_name_matches(import_name: &[u8], target_name: &[u8]) -> bool {
    !import_name.is_empty() && ascii_eq_ignore_case(import_name, target_name)
}

/// Minimal Win64 prologue instruction length decoder (aborts on RIP-relative ops).
/// Returns instruction length in bytes (`> 0`) or `-1` if unsupported / truncated.
pub fn win64_insn_len(code: &[u8]) -> i32 {
    if code.is_empty() {
        return -1;
    }
    let mut idx = 0usize;
    if (code[idx] & 0xF0) == 0x40 {
        idx += 1;
        if idx >= code.len() {
            return -1;
        }
    }
    let op = code[idx];
    if (0x50..=0x5F).contains(&op) || op == 0x90 {
        return (idx + 1) as i32;
    }
    if matches!(op, 0x89 | 0x8B | 0x8D | 0x33 | 0x31) {
        if idx + 1 >= code.len() {
            return -1;
        }
        let modrm = code[idx + 1];
        let m = modrm >> 6;
        let rm = modrm & 7;
        if m == 0 && rm == 5 {
            return -1; // RIP-relative: abort
        }
        let mut extra = 2usize;
        if m != 3 && rm == 4 {
            if idx + 2 >= code.len() {
                return -1;
            }
            let sib = code[idx + 2];
            extra += 1;
            if m == 0 && (sib & 7) == 5 {
                extra += 4;
            }
        }
        if m == 1 {
            extra += 1;
        } else if m == 2 {
            extra += 4;
        }
        let total = idx + extra;
        return if total <= code.len() { total as i32 } else { -1 };
    }
    if op == 0x83 {
        if idx + 1 >= code.len() {
            return -1;
        }
        let modrm = code[idx + 1];
        if (modrm >> 6) == 3 {
            let total = idx + 3;
            return if total <= code.len() { total as i32 } else { -1 };
        }
        return -1;
    }
    if op == 0x81 {
        if idx + 1 >= code.len() {
            return -1;
        }
        let modrm = code[idx + 1];
        if (modrm >> 6) == 3 {
            let total = idx + 6;
            return if total <= code.len() { total as i32 } else { -1 };
        }
        return -1;
    }
    if op == 0xC7 {
        if idx + 1 >= code.len() {
            return -1;
        }
        let modrm = code[idx + 1];
        let m = modrm >> 6;
        let rm = modrm & 7;
        if m == 0 && rm == 5 {
            return -1;
        }
        let mut extra = 2usize;
        if m != 3 && rm == 4 {
            extra += 1;
        }
        if m == 1 {
            extra += 1;
        } else if m == 2 {
            extra += 4;
        }
        let total = idx + extra + 4;
        return if total <= code.len() { total as i32 } else { -1 };
    }
    -1
}

unsafe fn cstr_slice<'a>(p: *const c_char) -> &'a [u8] {
    if p.is_null() {
        return &[];
    }
    let bytes = p as *const u8;
    let mut len = 0usize;
    while len < MAX_SCAN_LEN {
        if unsafe { *bytes.add(len) } == 0 {
            break;
        }
        len += 1;
    }
    unsafe { core::slice::from_raw_parts(bytes, len) }
}

unsafe fn wcstr_slice<'a>(p: *const u16) -> &'a [u16] {
    if p.is_null() {
        return &[];
    }
    let mut len = 0usize;
    while len < MAX_SCAN_LEN {
        if unsafe { *p.add(len) } == 0 {
            break;
        }
        len += 1;
    }
    unsafe { core::slice::from_raw_parts(p, len) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_redirect_classify_dll_a(path: *const c_char) -> u32 {
    if path.is_null() {
        return GCL_REDIR_NONE;
    }
    let s = unsafe { cstr_slice(path) };
    classify_dll_ascii(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_redirect_classify_dll_w(path: *const u16) -> u32 {
    if path.is_null() {
        return GCL_REDIR_NONE;
    }
    let s = unsafe { wcstr_slice(path) };
    classify_dll_utf16(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_redirect_classify_dll_flags_a(
    path: *const c_char,
    flags: u32,
) -> u32 {
    if path.is_null() {
        return GCL_REDIR_NONE;
    }
    let s = unsafe { cstr_slice(path) };
    classify_dll_ascii_with_flags(s, flags)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_redirect_classify_dll_flags_w(path: *const u16, flags: u32) -> u32 {
    if path.is_null() {
        return GCL_REDIR_NONE;
    }
    let s = unsafe { wcstr_slice(path) };
    classify_dll_utf16_with_flags(s, flags)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_redirect_env_enabled_a(val: *const c_char) -> i32 {
    if val.is_null() {
        return 0;
    }
    let s = unsafe { cstr_slice(val) };
    i32::from(env_opt_in_enabled(s))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_redirect_match_dll_a(
    path: *const c_char,
    name_a: *const c_char,
    name_b: *const c_char,
) -> i32 {
    if path.is_null() || name_a.is_null() || name_b.is_null() {
        return 0;
    }
    let s = unsafe { cstr_slice(path) };
    let a = unsafe { cstr_slice(name_a) };
    let b = unsafe { cstr_slice(name_b) };
    i32::from(match_dll_ascii(s, a, b))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_redirect_match_dll_w(
    path: *const u16,
    name_a: *const u16,
    name_b: *const u16,
) -> i32 {
    if path.is_null() || name_a.is_null() || name_b.is_null() {
        return 0;
    }
    let s = unsafe { wcstr_slice(path) };
    let a = unsafe { wcstr_slice(name_a) };
    let b = unsafe { wcstr_slice(name_b) };
    i32::from(match_dll_utf16(s, a, b))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_redirect_build_path_w(
    dir: *const u16,
    target: u32,
    out_buf: *mut u16,
    out_cap: usize,
) -> usize {
    if out_buf.is_null() || out_cap == 0 {
        return 0;
    }
    let dir_s = if dir.is_null() {
        &[][..]
    } else {
        unsafe { wcstr_slice(dir) }
    };
    let out = unsafe { core::slice::from_raw_parts_mut(out_buf, out_cap) };
    build_redirect_path_utf16(dir_s, target, out)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_redirect_build_path_from_module_w(
    module_path: *const u16,
    target: u32,
    out_buf: *mut u16,
    out_cap: usize,
) -> usize {
    if module_path.is_null() || out_buf.is_null() || out_cap == 0 {
        if !out_buf.is_null() && out_cap > 0 {
            unsafe { *out_buf = 0 };
        }
        return 0;
    }
    let mod_s = unsafe { wcstr_slice(module_path) };
    let out = unsafe { core::slice::from_raw_parts_mut(out_buf, out_cap) };
    build_redirect_path_from_module_utf16(mod_s, target, out)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_redirect_iat_name_matches(
    import_name: *const c_char,
    target_name: *const c_char,
) -> i32 {
    if import_name.is_null() || target_name.is_null() {
        return 0;
    }
    let imp = unsafe { cstr_slice(import_name) };
    let tgt = unsafe { cstr_slice(target_name) };
    i32::from(iat_name_matches(imp, tgt))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_redirect_win64_insn_len(code: *const u8, max_len: usize) -> i32 {
    if code.is_null() || max_len == 0 {
        return -1;
    }
    let slice = unsafe { core::slice::from_raw_parts(code, max_len) };
    win64_insn_len(slice)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_utf16(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn to_utf16_nul(s: &str) -> Vec<u16> {
        let mut v: Vec<u16> = s.encode_utf16().collect();
        v.push(0);
        v
    }

    fn from_utf16_nul(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16(&buf[..end]).unwrap()
    }

    #[test]
    fn classify_ascii_targets_and_case_insensitivity() {
        assert_eq!(classify_dll_ascii(b"nvcuda.dll"), GCL_REDIR_NVCUDA);
        assert_eq!(classify_dll_ascii(b"NVCUDA.DLL"), GCL_REDIR_NVCUDA);
        assert_eq!(classify_dll_ascii(b"NvCuDa"), GCL_REDIR_NVCUDA);
        assert_eq!(classify_dll_ascii(b"C:\\Windows\\System32\\nvcuda.dll"), GCL_REDIR_NVCUDA);

        assert_eq!(classify_dll_ascii(b"nvEncodeAPI64.dll"), GCL_REDIR_NVENC);
        assert_eq!(classify_dll_ascii(b"NVENCODEAPI64"), GCL_REDIR_NVENC);

        assert_eq!(classify_dll_ascii(b"nvcuvid.dll"), GCL_REDIR_NVCUVID);
        assert_eq!(classify_dll_ascii(b"NVCUVID"), GCL_REDIR_NVCUVID);

        assert_eq!(classify_dll_ascii(b"nvml.dll"), GCL_REDIR_NVML);
        assert_eq!(classify_dll_ascii(b"NVML"), GCL_REDIR_NVML);

        assert_eq!(classify_dll_ascii(b"nvapi64.dll"), GCL_REDIR_NVAPI64);
        assert_eq!(classify_dll_ascii(b"NVAPI64.DLL"), GCL_REDIR_NVAPI64);
        assert_eq!(classify_dll_ascii(b"NvApi64"), GCL_REDIR_NVAPI64);
        assert_eq!(
            classify_dll_ascii(b"C:\\Windows\\System32\\nvapi64.dll"),
            GCL_REDIR_NVAPI64
        );
        assert_eq!(DllTarget::from_u32(GCL_REDIR_NVAPI64), DllTarget::Nvapi64);

        assert_eq!(classify_dll_ascii(b"cudart64_12.dll"), GCL_REDIR_CUDART);
        assert_eq!(classify_dll_ascii(b"CUDART64_110.DLL"), GCL_REDIR_CUDART);
        assert_eq!(classify_dll_ascii(b"cudart64_128"), GCL_REDIR_CUDART);
    }

    #[test]
    fn classify_utf16_mixed_slashes_and_case() {
        assert_eq!(
            classify_dll_utf16(&to_utf16(r"C:\Windows/System32\NvCuda.DLL")),
            GCL_REDIR_NVCUDA
        );
        assert_eq!(
            classify_dll_utf16(&to_utf16(r"C:/Program Files\NVIDIA/nvEncodeAPI64.dll")),
            GCL_REDIR_NVENC
        );
        assert_eq!(
            classify_dll_utf16(&to_utf16(r"E:\gpu-compute-lab/win\gcl_kmdf/NVCUVID.dll")),
            GCL_REDIR_NVCUVID
        );
        assert_eq!(
            classify_dll_utf16(&to_utf16(r"\\?\C:\Windows\System32/NVML.DLL")),
            GCL_REDIR_NVML
        );
        assert_eq!(
            classify_dll_utf16(&to_utf16(r"C:\Windows\System32\NvApi64.DLL")),
            GCL_REDIR_NVAPI64
        );
        assert_eq!(
            classify_dll_utf16(&to_utf16(r"C:/Windows/System32/nvapi64")),
            GCL_REDIR_NVAPI64
        );
        assert_eq!(
            classify_dll_utf16(&to_utf16(r"C:\CUDA\v12.8/bin\Cudart64_12.dll")),
            GCL_REDIR_CUDART
        );
    }

    #[test]
    fn non_cuda_dlls_and_edge_cases_pass_through() {
        for name in [
            "kernel32.dll",
            "C:\\Windows\\System32\\ntdll.dll",
            "user32.dll",
            "nvcuda64.dll",
            "my_nvcuda.dll",
            "nvml_loader.dll",
            "cudart64_.dll",
            "cudart64_abc.dll",
            "cudart32_12.dll",
            "C:\\Windows\\System32\\",
            "",
        ] {
            assert_eq!(classify_dll_ascii(name.as_bytes()), GCL_REDIR_NONE, "ascii: {name}");
            assert_eq!(classify_dll_utf16(&to_utf16(name)), GCL_REDIR_NONE, "utf16: {name}");
        }
    }

    #[test]
    fn build_redirect_path_from_module_and_dir_joining() {
        let mut out = [0u16; 260];
        let self_path = to_utf16(r"E:\gpu-compute-lab\win\gcl_kmdf\gcl_redirect.dll");

        let n = build_redirect_path_from_module_utf16(&self_path, GCL_REDIR_NVCUDA, &mut out);
        assert_eq!(from_utf16_nul(&out), r"E:\gpu-compute-lab\win\gcl_kmdf\nvcuda.dll");
        assert_eq!(n, r"E:\gpu-compute-lab\win\gcl_kmdf\nvcuda.dll".len());

        let n = build_redirect_path_from_module_utf16(&self_path, GCL_REDIR_NVENC, &mut out);
        assert_eq!(from_utf16_nul(&out), r"E:\gpu-compute-lab\win\gcl_kmdf\nvEncodeAPI64.dll");
        assert_eq!(n, r"E:\gpu-compute-lab\win\gcl_kmdf\nvEncodeAPI64.dll".len());

        let n = build_redirect_path_from_module_utf16(&self_path, GCL_REDIR_NVCUVID, &mut out);
        assert_eq!(from_utf16_nul(&out), r"E:\gpu-compute-lab\win\gcl_kmdf\nvcuvid.dll");
        assert_eq!(n, r"E:\gpu-compute-lab\win\gcl_kmdf\nvcuvid.dll".len());

        let n = build_redirect_path_from_module_utf16(&self_path, GCL_REDIR_NVML, &mut out);
        assert_eq!(from_utf16_nul(&out), r"E:\gpu-compute-lab\win\gcl_kmdf\nvml.dll");
        assert_eq!(n, r"E:\gpu-compute-lab\win\gcl_kmdf\nvml.dll".len());

        let n = build_redirect_path_from_module_utf16(&self_path, GCL_REDIR_CUDART, &mut out);
        assert_eq!(from_utf16_nul(&out), r"E:\gpu-compute-lab\win\gcl_kmdf\gcl_cudart.dll");
        assert_eq!(n, r"E:\gpu-compute-lab\win\gcl_kmdf\gcl_cudart.dll".len());

        let n = build_redirect_path_from_module_utf16(&self_path, GCL_REDIR_NVAPI64, &mut out);
        assert_eq!(from_utf16_nul(&out), r"E:\gpu-compute-lab\win\gcl_kmdf\nvapi64.dll");
        assert_eq!(n, r"E:\gpu-compute-lab\win\gcl_kmdf\nvapi64.dll".len());

        // Trailing slash is not duplicated.
        let dir_slash = to_utf16(r"E:\gcl\");
        let n = build_redirect_path_utf16(&dir_slash, GCL_REDIR_NVML, &mut out);
        assert_eq!(from_utf16_nul(&out), r"E:\gcl\nvml.dll");
        assert_eq!(n, r"E:\gcl\nvml.dll".len());

        // Empty dir yields bare DLL name.
        let n = build_redirect_path_utf16(&[], GCL_REDIR_NVCUDA, &mut out);
        assert_eq!(from_utf16_nul(&out), "nvcuda.dll");
        assert_eq!(n, "nvcuda.dll".len());

        // Rooted path keeps leading backslash.
        let rooted = to_utf16(r"\gcl_redirect.dll");
        let n = build_redirect_path_from_module_utf16(&rooted, GCL_REDIR_NVML, &mut out);
        assert_eq!(from_utf16_nul(&out), r"\nvml.dll");
        assert_eq!(n, r"\nvml.dll".len());
    }

    #[test]
    fn build_redirect_path_buffer_overflow_bounds() {
        let dir = to_utf16(r"C:\dir");
        // Exact fit: "C:\dir\nvml.dll" = 15 chars + 1 NUL = 16 u16s.
        let mut exact = [0xBEEFu16; 16];
        let n = build_redirect_path_utf16(&dir, GCL_REDIR_NVML, &mut exact);
        assert_eq!(n, 15);
        assert_eq!(from_utf16_nul(&exact), r"C:\dir\nvml.dll");
        assert_eq!(exact[15], 0);

        // One short: must fail cleanly, NUL-terminate index 0, never panic.
        let mut short = [0xBEEFu16; 15];
        assert_eq!(build_redirect_path_utf16(&dir, GCL_REDIR_NVML, &mut short), 0);
        assert_eq!(short[0], 0);

        // Zero-length buffer.
        let mut empty: [u16; 0] = [];
        assert_eq!(build_redirect_path_utf16(&dir, GCL_REDIR_NVML, &mut empty), 0);

        // Invalid target.
        let mut out = [0xBEEFu16; 32];
        assert_eq!(build_redirect_path_utf16(&dir, GCL_REDIR_NONE, &mut out), 0);
        assert_eq!(out[0], 0);
    }

    #[test]
    fn iat_name_matching_and_win64_prologue_decoder() {
        assert!(iat_name_matches(b"nvcuda.dll", b"NVCUDA.DLL"));
        assert!(iat_name_matches(b"NVML.dll", b"nvml.dll"));
        assert!(!iat_name_matches(b"kernel32.dll", b"nvcuda.dll"));
        assert!(!iat_name_matches(b"", b"nvcuda.dll"));

        // 48 89 5C 24 08 = mov [rsp+8], rbx (5 bytes)
        assert_eq!(win64_insn_len(&[0x48, 0x89, 0x5C, 0x24, 0x08]), 5);
        // 57 = push rdi (1 byte), 41 56 = push r14 (2 bytes)
        assert_eq!(win64_insn_len(&[0x57]), 1);
        assert_eq!(win64_insn_len(&[0x41, 0x56]), 2);
        // 48 83 EC 20 = sub rsp, 0x20 (4 bytes)
        assert_eq!(win64_insn_len(&[0x48, 0x83, 0xEC, 0x20]), 4);
        // 48 81 EC 80 00 00 00 = sub rsp, 0x80 (7 bytes)
        assert_eq!(win64_insn_len(&[0x48, 0x81, 0xEC, 0x80, 0x00, 0x00, 0x00]), 7);
        // 48 8B 05 11 22 33 44 = mov rax, [rip+...] -> RIP-relative must abort (-1)
        assert_eq!(win64_insn_len(&[0x48, 0x8B, 0x05, 0x11, 0x22, 0x33, 0x44]), -1);
        // Truncated instruction must fail cleanly (-1)
        assert_eq!(win64_insn_len(&[0x48, 0x83, 0xEC]), -1);
        assert_eq!(win64_insn_len(&[]), -1);
    }

    #[test]
    fn ffi_entry_points_and_null_guards() {
        unsafe {
            assert_eq!(gcl_redirect_classify_dll_a(core::ptr::null()), GCL_REDIR_NONE);
            assert_eq!(gcl_redirect_classify_dll_w(core::ptr::null()), GCL_REDIR_NONE);
            assert_eq!(
                gcl_redirect_classify_dll_a(b"C:/foo\\NVCUDA.DLL\0".as_ptr() as *const c_char),
                GCL_REDIR_NVCUDA
            );
            let w = to_utf16_nul(r"C:\foo/nvml.dll");
            assert_eq!(gcl_redirect_classify_dll_w(w.as_ptr()), GCL_REDIR_NVML);

            assert_eq!(
                gcl_redirect_iat_name_matches(
                    b"NVCUDA.dll\0".as_ptr() as *const c_char,
                    b"nvcuda.dll\0".as_ptr() as *const c_char,
                ),
                1
            );
            assert_eq!(
                gcl_redirect_iat_name_matches(core::ptr::null(), b"nvcuda.dll\0".as_ptr() as *const c_char),
                0
            );

            let mod_w = to_utf16_nul(r"E:\gpu-compute-lab\win\gcl_kmdf\gcl_redirect.dll");
            let mut out = [0u16; 128];
            let n = gcl_redirect_build_path_from_module_w(
                mod_w.as_ptr(),
                GCL_REDIR_NVCUDA,
                out.as_mut_ptr(),
                out.len(),
            );
            assert!(n > 0);
            assert_eq!(from_utf16_nul(&out), r"E:\gpu-compute-lab\win\gcl_kmdf\nvcuda.dll");

            assert_eq!(
                gcl_redirect_build_path_from_module_w(
                    core::ptr::null(),
                    GCL_REDIR_NVCUDA,
                    out.as_mut_ptr(),
                    out.len(),
                ),
                0
            );
            assert_eq!(out[0], 0);
            assert_eq!(gcl_redirect_win64_insn_len(core::ptr::null(), 16), -1);

            // Opt-in GL/VK ICD FFI entry points + null guards.
            assert_eq!(
                gcl_redirect_classify_dll_flags_a(core::ptr::null(), GCL_REDIR_FLAG_GL_ICD),
                GCL_REDIR_NONE
            );
            assert_eq!(
                gcl_redirect_classify_dll_flags_w(core::ptr::null(), GCL_REDIR_FLAG_VK_ICD),
                GCL_REDIR_NONE
            );
            assert_eq!(
                gcl_redirect_classify_dll_flags_a(
                    b"C:\\Windows\\System32\\opengl32.dll\0".as_ptr() as *const c_char,
                    0
                ),
                GCL_REDIR_NONE
            );
            assert_eq!(
                gcl_redirect_classify_dll_flags_a(
                    b"C:\\Windows\\System32\\opengl32.dll\0".as_ptr() as *const c_char,
                    GCL_REDIR_FLAG_GL_ICD
                ),
                GCL_REDIR_GL_ICD
            );
            let vk_w = to_utf16_nul(r"C:\Windows\System32\vulkan-1.dll");
            assert_eq!(gcl_redirect_classify_dll_flags_w(vk_w.as_ptr(), 0), GCL_REDIR_NONE);
            assert_eq!(
                gcl_redirect_classify_dll_flags_w(vk_w.as_ptr(), GCL_REDIR_FLAG_VK_ICD),
                GCL_REDIR_VK_ICD
            );
            assert_eq!(gcl_redirect_env_enabled_a(core::ptr::null()), 0);
            assert_eq!(gcl_redirect_env_enabled_a(b"0\0".as_ptr() as *const c_char), 0);
            assert_eq!(gcl_redirect_env_enabled_a(b"1\0".as_ptr() as *const c_char), 1);
        }
    }

    #[test]
    fn opt_in_gl_and_vk_icd_default_untouched_and_flag_gated() {
        let gl_paths = [
            "opengl32.dll",
            "OPENGL32.DLL",
            "OpenGL32",
            r"C:\Windows\System32\opengl32.dll",
            r"C:/Windows/System32/OPENGL32.dll",
        ];
        let vk_paths = [
            "vulkan-1.dll",
            "VULKAN-1.DLL",
            "Vulkan-1",
            r"C:\Windows\System32\vulkan-1.dll",
            r"C:/Windows/System32/VULKAN-1.dll",
        ];

        // Default (flags = 0): opengl32.dll and vulkan-1.dll MUST remain untouched.
        for p in gl_paths.iter().chain(vk_paths.iter()) {
            assert_eq!(classify_dll_ascii(p.as_bytes()), GCL_REDIR_NONE, "default ascii: {p}");
            assert_eq!(classify_dll_utf16(&to_utf16(p)), GCL_REDIR_NONE, "default utf16: {p}");
        }

        // GCL6_GL_ICD=1 only redirects opengl32.dll -> gcl_gl_icd.dll; vulkan-1.dll stays untouched.
        for p in &gl_paths {
            assert_eq!(
                classify_dll_ascii_with_flags(p.as_bytes(), GCL_REDIR_FLAG_GL_ICD),
                GCL_REDIR_GL_ICD
            );
            assert_eq!(
                classify_dll_utf16_with_flags(&to_utf16(p), GCL_REDIR_FLAG_GL_ICD),
                GCL_REDIR_GL_ICD
            );
        }
        for p in &vk_paths {
            assert_eq!(
                classify_dll_ascii_with_flags(p.as_bytes(), GCL_REDIR_FLAG_GL_ICD),
                GCL_REDIR_NONE
            );
            assert_eq!(
                classify_dll_utf16_with_flags(&to_utf16(p), GCL_REDIR_FLAG_GL_ICD),
                GCL_REDIR_NONE
            );
        }

        // GCL6_VK_ICD=1 only redirects vulkan-1.dll -> gcl_vk_icd.dll; opengl32.dll stays untouched.
        for p in &vk_paths {
            assert_eq!(
                classify_dll_ascii_with_flags(p.as_bytes(), GCL_REDIR_FLAG_VK_ICD),
                GCL_REDIR_VK_ICD
            );
            assert_eq!(
                classify_dll_utf16_with_flags(&to_utf16(p), GCL_REDIR_FLAG_VK_ICD),
                GCL_REDIR_VK_ICD
            );
        }
        for p in &gl_paths {
            assert_eq!(
                classify_dll_ascii_with_flags(p.as_bytes(), GCL_REDIR_FLAG_VK_ICD),
                GCL_REDIR_NONE
            );
            assert_eq!(
                classify_dll_utf16_with_flags(&to_utf16(p), GCL_REDIR_FLAG_VK_ICD),
                GCL_REDIR_NONE
            );
        }

        // Both flags enabled: both resolve cleanly and map to gcl_gl_icd.dll / gcl_vk_icd.dll.
        let both = GCL_REDIR_FLAG_GL_ICD | GCL_REDIR_FLAG_VK_ICD;
        assert_eq!(classify_dll_ascii_with_flags(b"opengl32.dll", both), GCL_REDIR_GL_ICD);
        assert_eq!(classify_dll_ascii_with_flags(b"vulkan-1.dll", both), GCL_REDIR_VK_ICD);
        assert_eq!(DllTarget::from_u32(GCL_REDIR_GL_ICD), DllTarget::GlIcd);
        assert_eq!(DllTarget::from_u32(GCL_REDIR_VK_ICD), DllTarget::VkIcd);

        let mut out = [0u16; 260];
        let self_path = to_utf16(r"E:\gpu-compute-lab\win\gcl_kmdf\gcl_redirect.dll");
        let n_gl = build_redirect_path_from_module_utf16(&self_path, GCL_REDIR_GL_ICD, &mut out);
        assert_eq!(from_utf16_nul(&out), r"E:\gpu-compute-lab\win\gcl_kmdf\gcl_gl_icd.dll");
        assert_eq!(n_gl, r"E:\gpu-compute-lab\win\gcl_kmdf\gcl_gl_icd.dll".len());

        let n_vk = build_redirect_path_from_module_utf16(&self_path, GCL_REDIR_VK_ICD, &mut out);
        assert_eq!(from_utf16_nul(&out), r"E:\gpu-compute-lab\win\gcl_kmdf\gcl_vk_icd.dll");
        assert_eq!(n_vk, r"E:\gpu-compute-lab\win\gcl_kmdf\gcl_vk_icd.dll".len());

        // Strict env opt-in parsing ("1" only).
        assert!(env_opt_in_enabled(b"1"));
        for off in [&b""[..], b"0", b"2", b"10", b"true", b"false", b" 1"] {
            assert!(!env_opt_in_enabled(off));
        }
    }
}
