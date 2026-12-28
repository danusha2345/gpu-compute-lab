//! `#![no_std]` SPIR-V Compute -> NVIDIA PTX 7.8 translator.
//!
//! Translates validated SPIR-V 1.0..=1.6 `GLCompute` modules into universal PTX 7.8
//! (`.version 7.8`, `.target sm_75`, `.address_size 64`) targeting
//! `tid = %ctaid.x * %ntid.x + %tid.x` with an explicit element-count bounds guard
//! and 64-bit StorageBuffer pointer parameters sorted by `(descriptor_set, binding)`.

use crate::spirv::{
    SPIRV_DECORATION_BINDING, SPIRV_DECORATION_DESCRIPTOR_SET, SPIRV_EXEC_MODEL_GL_COMPUTE,
    SPIRV_HEADER_WORDS, SPIRV_MAX_BINDINGS, SPIRV_MAX_ENTRY_NAME, SpirvError, validate_spirv_words,
};

// SPIR-V opcodes handled by the translator
const OP_NOP: u16 = 0;
const OP_SOURCE: u16 = 3;
const OP_SOURCE_EXTENSION: u16 = 4;
const OP_NAME: u16 = 5;
const OP_MEMBER_NAME: u16 = 6;
const OP_EXT_INST_IMPORT: u16 = 11;
const OP_MEMORY_MODEL: u16 = 14;
const OP_ENTRY_POINT: u16 = 15;
const OP_EXECUTION_MODE: u16 = 16;
const OP_CAPABILITY: u16 = 17;
const OP_TYPE_VOID: u16 = 19;
const OP_TYPE_BOOL: u16 = 20;
const OP_TYPE_INT: u16 = 21;
const OP_TYPE_FLOAT: u16 = 22;
const OP_TYPE_VECTOR: u16 = 23;
const OP_TYPE_ARRAY: u16 = 28;
const OP_TYPE_RUNTIME_ARRAY: u16 = 29;
const OP_TYPE_STRUCT: u16 = 30;
const OP_TYPE_POINTER: u16 = 32;
const OP_TYPE_FUNCTION: u16 = 33;
const OP_CONSTANT: u16 = 43;
const OP_FUNCTION: u16 = 54;
const OP_FUNCTION_END: u16 = 56;
const OP_VARIABLE: u16 = 59;
const OP_LOAD: u16 = 61;
const OP_STORE: u16 = 62;
const OP_ACCESS_CHAIN: u16 = 65;
const OP_IN_BOUNDS_ACCESS_CHAIN: u16 = 66;
const OP_DECORATE: u16 = 71;
const OP_MEMBER_DECORATE: u16 = 72;
const OP_COMPOSITE_EXTRACT: u16 = 81;
const OP_IADD: u16 = 128;
const OP_FADD: u16 = 129;
const OP_ISUB: u16 = 130;
const OP_FSUB: u16 = 131;
const OP_IMUL: u16 = 132;
const OP_FMUL: u16 = 133;
const OP_LABEL: u16 = 248;
const OP_RETURN: u16 = 253;

// SPIR-V storage classes
const SC_INPUT: u32 = 1;
const SC_UNIFORM: u32 = 2;
const SC_STORAGE_BUFFER: u32 = 12;

// SPIR-V decorations / built-ins
const DECO_BUILT_IN: u32 = 11;
const BUILTIN_GLOBAL_INVOCATION_ID: u32 = 28;

const MAX_TRACKED_IDS: usize = 256;
const TID_X_REG: u32 = 3; // %r3 = %ctaid.x * %ntid.x + %tid.x
const FIRST_TEMP_U32_REG: u32 = 5; // %r0..%r4 reserved for tid + count

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PtxTranslateError {
    InvalidSpirv(SpirvError),
    MissingEntryPoint,
    NotComputeShader,
    MissingEntryFunction,
    BoundTooLarge,
    TooManyBindings,
    UnsupportedInstruction(u16),
    InvalidOperand,
    OutputBufferTooSmall,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclPtxBinding {
    pub descriptor_set: u32,
    pub binding: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GclPtxMeta {
    pub local_size: [u32; 3],
    pub binding_count: u32,
    pub bindings: [GclPtxBinding; SPIRV_MAX_BINDINGS],
    pub entry_name: [u8; SPIRV_MAX_ENTRY_NAME],
}

impl GclPtxMeta {
    pub const fn empty() -> Self {
        Self {
            local_size: [1, 1, 1],
            binding_count: 0,
            bindings: [GclPtxBinding {
                descriptor_set: 0,
                binding: 0,
            }; SPIRV_MAX_BINDINGS],
            entry_name: [0u8; SPIRV_MAX_ENTRY_NAME],
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum ScalarTy {
    F32,
    U32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum TypeKind {
    None,
    Void,
    Bool,
    Int32,
    Float32,
    Vector { elem_ty: u32, count: u32 },
    Array { elem_ty: u32 },
    RuntimeArray { elem_ty: u32 },
    Struct { first_member_ty: u32 },
    Pointer { storage_class: u32, pointee_ty: u32 },
    Function,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum ValKind {
    None,
    ConstU32(u32),
    ConstF32(u32),
    GlobalInvocationIdPtr,
    GlobalInvocationIdXPtr,
    GlobalInvocationIdVec,
    StorageBufferPtr { param_idx: usize },
    GlobalElemPtr { addr_reg: u32, scalar: ScalarTy },
    RegU32(u32),
    RegF32(u32),
}

#[derive(Copy, Clone, Debug)]
struct StorageBufParam {
    var_id: u32,
    descriptor_set: u32,
    binding: u32,
}

struct PtxWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
    overflow: bool,
}

impl<'a> PtxWriter<'a> {
    fn new(buf: &'a mut [u8]) -> Self {
        Self {
            buf,
            pos: 0,
            overflow: false,
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        if self.overflow {
            return;
        }
        // Always leave 1 byte for trailing NUL terminator
        if self.pos + bytes.len() + 1 > self.buf.len() {
            self.overflow = true;
            return;
        }
        self.buf[self.pos..self.pos + bytes.len()].copy_from_slice(bytes);
        self.pos += bytes.len();
    }

    fn write_str(&mut self, s: &str) {
        self.write_bytes(s.as_bytes());
    }

    fn write_u32(&mut self, mut v: u32) {
        let mut tmp = [0u8; 10];
        let mut len = 0usize;
        if v == 0 {
            self.write_bytes(b"0");
            return;
        }
        while v > 0 {
            tmp[len] = b'0' + (v % 10) as u8;
            v /= 10;
            len += 1;
        }
        while len > 0 {
            len -= 1;
            self.write_bytes(&tmp[len..len + 1]);
        }
    }

    fn write_hex_u32(&mut self, v: u32) {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let mut out = [0u8; 8];
        for i in 0..8 {
            let shift = (7 - i) * 4;
            out[i] = HEX[((v >> shift) & 0xF) as usize];
        }
        self.write_bytes(&out);
    }

    fn finish(self) -> Result<usize, PtxTranslateError> {
        if self.overflow || self.pos >= self.buf.len() {
            return Err(PtxTranslateError::OutputBufferTooSmall);
        }
        self.buf[self.pos] = 0;
        Ok(self.pos)
    }
}

fn resolve_scalar_type(types: &[TypeKind; MAX_TRACKED_IDS], mut ty_id: u32) -> Option<ScalarTy> {
    let mut hops = 0usize;
    while hops < 8 {
        hops += 1;
        let idx = ty_id as usize;
        if idx == 0 || idx >= MAX_TRACKED_IDS {
            return None;
        }
        match types[idx] {
            TypeKind::Float32 => return Some(ScalarTy::F32),
            TypeKind::Int32 => return Some(ScalarTy::U32),
            TypeKind::Pointer { pointee_ty, .. } => ty_id = pointee_ty,
            TypeKind::Struct { first_member_ty } => ty_id = first_member_ty,
            TypeKind::RuntimeArray { elem_ty } | TypeKind::Array { elem_ty } => ty_id = elem_ty,
            TypeKind::Vector { elem_ty, .. } => ty_id = elem_ty,
            _ => return None,
        }
    }
    None
}

fn sanitize_ptx_ident(src: &[u8], out: &mut [u8; SPIRV_MAX_ENTRY_NAME]) -> usize {
    let mut len = 0usize;
    for &b in src {
        if b == 0 || len >= SPIRV_MAX_ENTRY_NAME - 1 {
            break;
        }
        let ok = b.is_ascii_alphanumeric() || b == b'_';
        out[len] = if ok { b } else { b'_' };
        len += 1;
    }
    if len == 0 {
        out[..4].copy_from_slice(b"main");
        len = 4;
    } else if out[0].is_ascii_digit() && len < SPIRV_MAX_ENTRY_NAME - 1 {
        let mut i = len;
        while i > 0 {
            out[i] = out[i - 1];
            i -= 1;
        }
        out[0] = b'_';
        len += 1;
    }
    out[len] = 0;
    len
}

fn materialize_f32(
    val: ValKind,
    next_f32: &mut u32,
    w: &mut PtxWriter<'_>,
) -> Result<u32, PtxTranslateError> {
    match val {
        ValKind::RegF32(r) => Ok(r),
        ValKind::ConstF32(bits) => {
            let r = *next_f32;
            *next_f32 += 1;
            w.write_str("    mov.f32 %f");
            w.write_u32(r);
            w.write_str(", 0f");
            w.write_hex_u32(bits);
            w.write_str(";\n");
            Ok(r)
        }
        _ => Err(PtxTranslateError::InvalidOperand),
    }
}

fn materialize_u32(
    val: ValKind,
    next_u32: &mut u32,
    w: &mut PtxWriter<'_>,
) -> Result<u32, PtxTranslateError> {
    match val {
        ValKind::RegU32(r) => Ok(r),
        ValKind::ConstU32(c) => {
            let r = *next_u32;
            *next_u32 += 1;
            w.write_str("    mov.u32 %r");
            w.write_u32(r);
            w.write_str(", ");
            w.write_u32(c);
            w.write_str(";\n");
            Ok(r)
        }
        _ => Err(PtxTranslateError::InvalidOperand),
    }
}

/// Translates a SPIR-V compute shader module into universal PTX 7.8 (`sm_75`, 64-bit).
///
/// Writes a NUL-terminated PTX string into `out_ptx` and returns `(ptx_len, meta)`.
pub fn translate_spirv_to_ptx(
    words: &[u32],
    out_ptx: &mut [u8],
) -> Result<(usize, GclPtxMeta), PtxTranslateError> {
    let info = validate_spirv_words(words).map_err(PtxTranslateError::InvalidSpirv)?;
    if !info.has_entry_point {
        return Err(PtxTranslateError::MissingEntryPoint);
    }
    if info.execution_model != SPIRV_EXEC_MODEL_GL_COMPUTE {
        return Err(PtxTranslateError::NotComputeShader);
    }
    if info.bound as usize >= MAX_TRACKED_IDS {
        return Err(PtxTranslateError::BoundTooLarge);
    }

    let mut types = [TypeKind::None; MAX_TRACKED_IDS];
    let mut vals = [ValKind::None; MAX_TRACKED_IDS];
    let mut is_builtin_gid = [false; MAX_TRACKED_IDS];
    let mut deco_set = [0u32; MAX_TRACKED_IDS];
    let mut deco_binding = [0u32; MAX_TRACKED_IDS];
    let mut has_binding = [false; MAX_TRACKED_IDS];

    let mut params = [StorageBufParam {
        var_id: 0,
        descriptor_set: 0,
        binding: 0,
    }; SPIRV_MAX_BINDINGS];
    let mut param_count = 0usize;

    // Pass 1: collect decorations, types, constants, and module-scope variables
    let mut idx = SPIRV_HEADER_WORDS;
    let mut in_any_func = false;
    let mut found_entry_func = false;
    let mut entry_func_start = 0usize;

    while idx < words.len() {
        let header = words[idx];
        let inst_words = (header >> 16) as usize;
        let opcode = (header & 0xFFFF) as u16;
        let inst = &words[idx..idx + inst_words];

        match opcode {
            OP_DECORATE => {
                if inst.len() >= 4 {
                    let target = inst[1] as usize;
                    let deco = inst[2];
                    if target < MAX_TRACKED_IDS {
                        if deco == DECO_BUILT_IN && inst[3] == BUILTIN_GLOBAL_INVOCATION_ID {
                            is_builtin_gid[target] = true;
                        } else if deco == SPIRV_DECORATION_DESCRIPTOR_SET {
                            deco_set[target] = inst[3];
                        } else if deco == SPIRV_DECORATION_BINDING {
                            deco_binding[target] = inst[3];
                            has_binding[target] = true;
                        }
                    }
                }
            }
            OP_TYPE_VOID => {
                if inst.len() >= 2 && (inst[1] as usize) < MAX_TRACKED_IDS {
                    types[inst[1] as usize] = TypeKind::Void;
                }
            }
            OP_TYPE_BOOL => {
                if inst.len() >= 2 && (inst[1] as usize) < MAX_TRACKED_IDS {
                    types[inst[1] as usize] = TypeKind::Bool;
                }
            }
            OP_TYPE_INT => {
                if inst.len() >= 4 && (inst[1] as usize) < MAX_TRACKED_IDS && inst[2] == 32 {
                    types[inst[1] as usize] = TypeKind::Int32;
                }
            }
            OP_TYPE_FLOAT => {
                if inst.len() >= 3 && (inst[1] as usize) < MAX_TRACKED_IDS && inst[2] == 32 {
                    types[inst[1] as usize] = TypeKind::Float32;
                }
            }
            OP_TYPE_VECTOR => {
                if inst.len() >= 4 && (inst[1] as usize) < MAX_TRACKED_IDS {
                    types[inst[1] as usize] = TypeKind::Vector {
                        elem_ty: inst[2],
                        count: inst[3],
                    };
                }
            }
            OP_TYPE_ARRAY => {
                if inst.len() >= 4 && (inst[1] as usize) < MAX_TRACKED_IDS {
                    types[inst[1] as usize] = TypeKind::Array { elem_ty: inst[2] };
                }
            }
            OP_TYPE_RUNTIME_ARRAY => {
                if inst.len() >= 3 && (inst[1] as usize) < MAX_TRACKED_IDS {
                    types[inst[1] as usize] = TypeKind::RuntimeArray { elem_ty: inst[2] };
                }
            }
            OP_TYPE_STRUCT => {
                if inst.len() >= 3 && (inst[1] as usize) < MAX_TRACKED_IDS {
                    types[inst[1] as usize] = TypeKind::Struct {
                        first_member_ty: inst[2],
                    };
                }
            }
            OP_TYPE_POINTER => {
                if inst.len() >= 4 && (inst[1] as usize) < MAX_TRACKED_IDS {
                    types[inst[1] as usize] = TypeKind::Pointer {
                        storage_class: inst[2],
                        pointee_ty: inst[3],
                    };
                }
            }
            OP_TYPE_FUNCTION => {
                if inst.len() >= 3 && (inst[1] as usize) < MAX_TRACKED_IDS {
                    types[inst[1] as usize] = TypeKind::Function;
                }
            }
            OP_CONSTANT => {
                if inst.len() >= 4 {
                    let ty = inst[1] as usize;
                    let id = inst[2] as usize;
                    if ty < MAX_TRACKED_IDS && id < MAX_TRACKED_IDS {
                        match types[ty] {
                            TypeKind::Int32 => vals[id] = ValKind::ConstU32(inst[3]),
                            TypeKind::Float32 => vals[id] = ValKind::ConstF32(inst[3]),
                            _ => {}
                        }
                    }
                }
            }
            OP_VARIABLE if !in_any_func => {
                if inst.len() >= 4 {
                    let id = inst[2] as usize;
                    let sc = inst[3];
                    if id < MAX_TRACKED_IDS {
                        if sc == SC_INPUT && is_builtin_gid[id] {
                            vals[id] = ValKind::GlobalInvocationIdPtr;
                        } else if sc == SC_STORAGE_BUFFER
                            || (sc == SC_UNIFORM && has_binding[id])
                        {
                            if param_count >= SPIRV_MAX_BINDINGS {
                                return Err(PtxTranslateError::TooManyBindings);
                            }
                            params[param_count] = StorageBufParam {
                                var_id: id as u32,
                                descriptor_set: deco_set[id],
                                binding: deco_binding[id],
                            };
                            param_count += 1;
                        }
                    }
                }
            }
            OP_FUNCTION => {
                in_any_func = true;
                if inst.len() >= 5 && inst[2] == info.entry_point_id {
                    found_entry_func = true;
                    entry_func_start = idx + inst_words;
                }
            }
            OP_FUNCTION_END => {
                in_any_func = false;
            }
            _ => {}
        }

        idx += inst_words;
    }

    if !found_entry_func {
        return Err(PtxTranslateError::MissingEntryFunction);
    }

    // Sort StorageBuffer parameters deterministically by (descriptor_set, binding)
    for i in 0..param_count {
        for j in (i + 1)..param_count {
            let a = (params[i].descriptor_set, params[i].binding);
            let b = (params[j].descriptor_set, params[j].binding);
            if b < a {
                let tmp = params[i];
                params[i] = params[j];
                params[j] = tmp;
            }
        }
    }

    for i in 0..param_count {
        vals[params[i].var_id as usize] = ValKind::StorageBufferPtr { param_idx: i };
    }

    let mut meta = GclPtxMeta::empty();
    meta.local_size = if info.has_local_size {
        [
            info.local_size[0].max(1),
            info.local_size[1].max(1),
            info.local_size[2].max(1),
        ]
    } else {
        [1, 1, 1]
    };
    meta.binding_count = param_count as u32;
    for i in 0..param_count {
        meta.bindings[i] = GclPtxBinding {
            descriptor_set: params[i].descriptor_set,
            binding: params[i].binding,
        };
    }
    let name_len = sanitize_ptx_ident(info.entry_name_bytes(), &mut meta.entry_name);

    // Emit PTX 7.8 header + prologue
    let mut w = PtxWriter::new(out_ptx);
    w.write_str(".version 7.8\n.target sm_75\n.address_size 64\n\n.visible .entry ");
    w.write_bytes(&meta.entry_name[..name_len]);
    w.write_str("(\n");
    for i in 0..param_count {
        w.write_str("    .param .u64 p_buf_");
        w.write_u32(i as u32);
        w.write_str(",\n");
    }
    w.write_str("    .param .u32 p_count\n)\n{\n");
    w.write_str("    .reg .pred %p<4>;\n");
    w.write_str("    .reg .u32 %r<128>;\n");
    w.write_str("    .reg .f32 %f<128>;\n");
    w.write_str("    .reg .u64 %rd<128>;\n\n");

    // GlobalInvocationId.x = %ctaid.x * %ntid.x + %tid.x with bounds guard
    w.write_str("    mov.u32 %r0, %ctaid.x;\n");
    w.write_str("    mov.u32 %r1, %ntid.x;\n");
    w.write_str("    mov.u32 %r2, %tid.x;\n");
    w.write_str("    mad.lo.u32 %r3, %r0, %r1, %r2;\n");
    w.write_str("    ld.param.u32 %r4, [p_count];\n");
    w.write_str("    setp.ge.u32 %p1, %r3, %r4;\n");
    w.write_str("    @%p1 bra L_exit;\n\n");

    // Load StorageBuffer base pointers into %rd0..%rd{param_count-1}
    for i in 0..param_count {
        w.write_str("    ld.param.u64 %rd");
        w.write_u32(i as u32);
        w.write_str(", [p_buf_");
        w.write_u32(i as u32);
        w.write_str("];\n");
    }
    if param_count > 0 {
        w.write_str("\n");
    }

    let mut next_u32: u32 = FIRST_TEMP_U32_REG;
    let mut next_f32: u32 = 0;
    let mut next_u64: u32 = param_count as u32;

    // Pass 2: translate entry function body
    let mut pc = entry_func_start;
    while pc < words.len() {
        let header = words[pc];
        let inst_words = (header >> 16) as usize;
        let opcode = (header & 0xFFFF) as u16;
        let inst = &words[pc..pc + inst_words];
        pc += inst_words;

        match opcode {
            OP_FUNCTION_END => break,
            OP_LABEL | OP_NOP | OP_NAME | OP_MEMBER_NAME | OP_SOURCE | OP_SOURCE_EXTENSION
            | OP_CAPABILITY | OP_EXT_INST_IMPORT | OP_MEMORY_MODEL | OP_ENTRY_POINT
            | OP_EXECUTION_MODE | OP_DECORATE | OP_MEMBER_DECORATE => {}
            OP_RETURN => {
                w.write_str("    bra L_exit;\n");
            }
            OP_ACCESS_CHAIN | OP_IN_BOUNDS_ACCESS_CHAIN => {
                if inst.len() < 5 {
                    return Err(PtxTranslateError::InvalidOperand);
                }
                let res_ty = inst[1];
                let res_id = inst[2] as usize;
                let base_id = inst[3] as usize;
                if res_id >= MAX_TRACKED_IDS || base_id >= MAX_TRACKED_IDS {
                    return Err(PtxTranslateError::InvalidOperand);
                }
                match vals[base_id] {
                    ValKind::GlobalInvocationIdPtr => {
                        let idx0 = inst[4] as usize;
                        if idx0 >= MAX_TRACKED_IDS {
                            return Err(PtxTranslateError::InvalidOperand);
                        }
                        if matches!(vals[idx0], ValKind::ConstU32(0)) {
                            vals[res_id] = ValKind::GlobalInvocationIdXPtr;
                        } else {
                            return Err(PtxTranslateError::InvalidOperand);
                        }
                    }
                    ValKind::StorageBufferPtr { param_idx } => {
                        // Typical SSBO struct layout: OpAccessChain %ptr %buf %const_0 %elem_idx
                        let elem_idx_id = inst[inst.len() - 1] as usize;
                        if elem_idx_id >= MAX_TRACKED_IDS {
                            return Err(PtxTranslateError::InvalidOperand);
                        }
                        let scalar = resolve_scalar_type(&types, res_ty)
                            .ok_or(PtxTranslateError::InvalidOperand)?;
                        let idx_reg = materialize_u32(vals[elem_idx_id], &mut next_u32, &mut w)?;
                        let off_reg = next_u64;
                        let addr_reg = next_u64 + 1;
                        next_u64 += 2;
                        w.write_str("    mul.wide.u32 %rd");
                        w.write_u32(off_reg);
                        w.write_str(", %r");
                        w.write_u32(idx_reg);
                        w.write_str(", 4;\n");
                        w.write_str("    add.u64 %rd");
                        w.write_u32(addr_reg);
                        w.write_str(", %rd");
                        w.write_u32(param_idx as u32);
                        w.write_str(", %rd");
                        w.write_u32(off_reg);
                        w.write_str(";\n");
                        vals[res_id] = ValKind::GlobalElemPtr { addr_reg, scalar };
                    }
                    _ => return Err(PtxTranslateError::InvalidOperand),
                }
            }
            OP_LOAD => {
                if inst.len() < 4 {
                    return Err(PtxTranslateError::InvalidOperand);
                }
                let res_id = inst[2] as usize;
                let ptr_id = inst[3] as usize;
                if res_id >= MAX_TRACKED_IDS || ptr_id >= MAX_TRACKED_IDS {
                    return Err(PtxTranslateError::InvalidOperand);
                }
                match vals[ptr_id] {
                    ValKind::GlobalInvocationIdPtr => {
                        vals[res_id] = ValKind::GlobalInvocationIdVec;
                    }
                    ValKind::GlobalInvocationIdXPtr => {
                        vals[res_id] = ValKind::RegU32(TID_X_REG);
                    }
                    ValKind::GlobalElemPtr { addr_reg, scalar } => match scalar {
                        ScalarTy::F32 => {
                            let dst = next_f32;
                            next_f32 += 1;
                            w.write_str("    ld.global.f32 %f");
                            w.write_u32(dst);
                            w.write_str(", [%rd");
                            w.write_u32(addr_reg);
                            w.write_str("];\n");
                            vals[res_id] = ValKind::RegF32(dst);
                        }
                        ScalarTy::U32 => {
                            let dst = next_u32;
                            next_u32 += 1;
                            w.write_str("    ld.global.u32 %r");
                            w.write_u32(dst);
                            w.write_str(", [%rd");
                            w.write_u32(addr_reg);
                            w.write_str("];\n");
                            vals[res_id] = ValKind::RegU32(dst);
                        }
                    },
                    _ => return Err(PtxTranslateError::InvalidOperand),
                }
            }
            OP_COMPOSITE_EXTRACT => {
                if inst.len() < 5 {
                    return Err(PtxTranslateError::InvalidOperand);
                }
                let res_id = inst[2] as usize;
                let comp_id = inst[3] as usize;
                let comp_idx = inst[4];
                if res_id >= MAX_TRACKED_IDS || comp_id >= MAX_TRACKED_IDS {
                    return Err(PtxTranslateError::InvalidOperand);
                }
                if matches!(vals[comp_id], ValKind::GlobalInvocationIdVec) && comp_idx == 0 {
                    vals[res_id] = ValKind::RegU32(TID_X_REG);
                } else {
                    return Err(PtxTranslateError::InvalidOperand);
                }
            }
            OP_STORE => {
                if inst.len() < 3 {
                    return Err(PtxTranslateError::InvalidOperand);
                }
                let ptr_id = inst[1] as usize;
                let obj_id = inst[2] as usize;
                if ptr_id >= MAX_TRACKED_IDS || obj_id >= MAX_TRACKED_IDS {
                    return Err(PtxTranslateError::InvalidOperand);
                }
                match vals[ptr_id] {
                    ValKind::GlobalElemPtr { addr_reg, scalar } => match scalar {
                        ScalarTy::F32 => {
                            let src = materialize_f32(vals[obj_id], &mut next_f32, &mut w)?;
                            w.write_str("    st.global.f32 [%rd");
                            w.write_u32(addr_reg);
                            w.write_str("], %f");
                            w.write_u32(src);
                            w.write_str(";\n");
                        }
                        ScalarTy::U32 => {
                            let src = materialize_u32(vals[obj_id], &mut next_u32, &mut w)?;
                            w.write_str("    st.global.u32 [%rd");
                            w.write_u32(addr_reg);
                            w.write_str("], %r");
                            w.write_u32(src);
                            w.write_str(";\n");
                        }
                    },
                    _ => return Err(PtxTranslateError::InvalidOperand),
                }
            }
            OP_FADD | OP_FSUB | OP_FMUL => {
                if inst.len() < 5 {
                    return Err(PtxTranslateError::InvalidOperand);
                }
                let res_id = inst[2] as usize;
                let lhs_id = inst[3] as usize;
                let rhs_id = inst[4] as usize;
                if res_id >= MAX_TRACKED_IDS
                    || lhs_id >= MAX_TRACKED_IDS
                    || rhs_id >= MAX_TRACKED_IDS
                {
                    return Err(PtxTranslateError::InvalidOperand);
                }
                let lhs = materialize_f32(vals[lhs_id], &mut next_f32, &mut w)?;
                let rhs = materialize_f32(vals[rhs_id], &mut next_f32, &mut w)?;
                let dst = next_f32;
                next_f32 += 1;
                let op = match opcode {
                    OP_FADD => "    add.f32 %f",
                    OP_FSUB => "    sub.f32 %f",
                    _ => "    mul.f32 %f",
                };
                w.write_str(op);
                w.write_u32(dst);
                w.write_str(", %f");
                w.write_u32(lhs);
                w.write_str(", %f");
                w.write_u32(rhs);
                w.write_str(";\n");
                vals[res_id] = ValKind::RegF32(dst);
            }
            OP_IADD | OP_ISUB | OP_IMUL => {
                if inst.len() < 5 {
                    return Err(PtxTranslateError::InvalidOperand);
                }
                let res_id = inst[2] as usize;
                let lhs_id = inst[3] as usize;
                let rhs_id = inst[4] as usize;
                if res_id >= MAX_TRACKED_IDS
                    || lhs_id >= MAX_TRACKED_IDS
                    || rhs_id >= MAX_TRACKED_IDS
                {
                    return Err(PtxTranslateError::InvalidOperand);
                }
                let lhs = materialize_u32(vals[lhs_id], &mut next_u32, &mut w)?;
                let rhs = materialize_u32(vals[rhs_id], &mut next_u32, &mut w)?;
                let dst = next_u32;
                next_u32 += 1;
                let op = match opcode {
                    OP_IADD => "    add.u32 %r",
                    OP_ISUB => "    sub.u32 %r",
                    _ => "    mul.lo.u32 %r",
                };
                w.write_str(op);
                w.write_u32(dst);
                w.write_str(", %r");
                w.write_u32(lhs);
                w.write_str(", %r");
                w.write_u32(rhs);
                w.write_str(";\n");
                vals[res_id] = ValKind::RegU32(dst);
            }
            other => {
                return Err(PtxTranslateError::UnsupportedInstruction(other));
            }
        }
    }

    w.write_str("\nL_exit:\n    ret;\n}\n");
    let len = w.finish()?;
    Ok((len, meta))
}
