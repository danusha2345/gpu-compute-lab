use crate::{
    GCL_UMD_ERR_BAD_MAGIC, GCL_UMD_ERR_BUFFER_TOO_SMALL, GCL_UMD_ERR_UNSUPPORTED, GCL_UMD_OK,
};

/// `'GCL6'` little-endian magic matching `kernel/wddm_vidpn.rs`.
pub const GCL_ESCAPE_MAGIC: u32 = 0x364C_4347;

pub const GCL_ESC_QUERY_INFO: u32 = 1;
pub const GCL_ESC_QUERY_NODE: u32 = 2;
pub const GCL_ESC_COMPUTE_SUBMIT: u32 = 3;
pub const GCL_ESC_SYNC_FENCE: u32 = 4;
pub const GCL_ESC_QUERY_VIDPN: u32 = 5;

pub const GCL_ESCAPE_HEADER_BYTES: u32 = 16;
pub const GCL_ESCAPE_QUERY_INFO_BYTES: u32 = 64;
pub const GCL_ESCAPE_QUERY_NODE_BYTES: u32 = 72;
pub const GCL_ESCAPE_COMPUTE_SUBMIT_BYTES: u32 = 48;
pub const GCL_ESCAPE_SYNC_FENCE_BYTES: u32 = 40;
pub const GCL_ESCAPE_QUERY_VIDPN_BYTES: u32 = 64;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclUmdEscapeHeader {
    pub magic: u32,
    pub opcode: u32,
    pub arg0: u32,
    pub status: u32,
}

impl GclUmdEscapeHeader {
    pub const fn zeroed() -> Self {
        Self {
            magic: 0,
            opcode: 0,
            arg0: 0,
            status: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclUmdComputeSubmitPayload {
    pub node_index: u32,
    pub flags: u32,
    pub cmd_gpu_va: u64,
    pub cmd_bytes: u64,
    pub fence_value: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GclUmdSyncFencePayload {
    pub node_index: u32,
    pub wait_flags: u32,
    pub fence_value: u64,
    pub timeout_ns: u64,
}

/// Returns `(min_in_bytes, min_out_bytes)` matching `kernel/wddm_vidpn.rs`.
pub const fn escape_packet_min_sizes(opcode: u32) -> Option<(u32, u32)> {
    match opcode {
        GCL_ESC_QUERY_INFO => Some((GCL_ESCAPE_HEADER_BYTES, GCL_ESCAPE_QUERY_INFO_BYTES)),
        GCL_ESC_QUERY_NODE => Some((GCL_ESCAPE_HEADER_BYTES, GCL_ESCAPE_QUERY_NODE_BYTES)),
        GCL_ESC_COMPUTE_SUBMIT => Some((
            GCL_ESCAPE_COMPUTE_SUBMIT_BYTES,
            GCL_ESCAPE_COMPUTE_SUBMIT_BYTES,
        )),
        GCL_ESC_SYNC_FENCE => Some((GCL_ESCAPE_SYNC_FENCE_BYTES, GCL_ESCAPE_SYNC_FENCE_BYTES)),
        GCL_ESC_QUERY_VIDPN => Some((GCL_ESCAPE_HEADER_BYTES, GCL_ESCAPE_QUERY_VIDPN_BYTES)),
        _ => None,
    }
}

/// Encodes a `'GCL6'` `D3DKMTEscape` packet sized to `max(min_out_bytes, 16 + payload.len())`
/// so the single private-driver-data buffer satisfies both input and output minimums.
pub fn encode_escape_packet(
    opcode: u32,
    arg0: u32,
    payload: &[u8],
    out_buf: &mut [u8],
    out_written: &mut u32,
) -> u32 {
    let (min_in, min_out) = match escape_packet_min_sizes(opcode) {
        Some(v) => v,
        None => return GCL_UMD_ERR_UNSUPPORTED,
    };

    let req_payload_min = (min_in - GCL_ESCAPE_HEADER_BYTES) as usize;
    if payload.len() < req_payload_min {
        return GCL_UMD_ERR_BUFFER_TOO_SMALL;
    }

    let total_len = (GCL_ESCAPE_HEADER_BYTES as usize + payload.len()).max(min_out as usize);
    if out_buf.len() < total_len {
        return GCL_UMD_ERR_BUFFER_TOO_SMALL;
    }

    for b in &mut out_buf[..total_len] {
        *b = 0;
    }
    out_buf[0..4].copy_from_slice(&GCL_ESCAPE_MAGIC.to_le_bytes());
    out_buf[4..8].copy_from_slice(&opcode.to_le_bytes());
    out_buf[8..12].copy_from_slice(&arg0.to_le_bytes());
    out_buf[12..16].copy_from_slice(&0u32.to_le_bytes());
    if !payload.is_empty() {
        out_buf[16..16 + payload.len()].copy_from_slice(payload);
    }

    *out_written = total_len as u32;
    GCL_UMD_OK
}

pub fn decode_escape_header(buf: &[u8], out_hdr: &mut GclUmdEscapeHeader) -> u32 {
    if buf.len() < GCL_ESCAPE_HEADER_BYTES as usize {
        return GCL_UMD_ERR_BUFFER_TOO_SMALL;
    }
    let magic = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    if magic != GCL_ESCAPE_MAGIC {
        return GCL_UMD_ERR_BAD_MAGIC;
    }
    let opcode = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
    if escape_packet_min_sizes(opcode).is_none() {
        return GCL_UMD_ERR_UNSUPPORTED;
    }
    let arg0 = u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]);
    let status = u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]);
    *out_hdr = GclUmdEscapeHeader {
        magic,
        opcode,
        arg0,
        status,
    };
    GCL_UMD_OK
}

pub fn encode_compute_submit(
    arg0: u32,
    payload: &GclUmdComputeSubmitPayload,
    out_buf: &mut [u8],
    out_written: &mut u32,
) -> u32 {
    let mut raw = [0u8; 32];
    raw[0..4].copy_from_slice(&payload.node_index.to_le_bytes());
    raw[4..8].copy_from_slice(&payload.flags.to_le_bytes());
    raw[8..16].copy_from_slice(&payload.cmd_gpu_va.to_le_bytes());
    raw[16..24].copy_from_slice(&payload.cmd_bytes.to_le_bytes());
    raw[24..32].copy_from_slice(&payload.fence_value.to_le_bytes());
    encode_escape_packet(GCL_ESC_COMPUTE_SUBMIT, arg0, &raw, out_buf, out_written)
}

pub fn decode_compute_submit(buf: &[u8]) -> Result<GclUmdComputeSubmitPayload, u32> {
    let mut hdr = GclUmdEscapeHeader::zeroed();
    let rc = decode_escape_header(buf, &mut hdr);
    if rc != GCL_UMD_OK {
        return Err(rc);
    }
    if hdr.opcode != GCL_ESC_COMPUTE_SUBMIT {
        return Err(GCL_UMD_ERR_UNSUPPORTED);
    }
    if buf.len() < GCL_ESCAPE_COMPUTE_SUBMIT_BYTES as usize {
        return Err(GCL_UMD_ERR_BUFFER_TOO_SMALL);
    }
    Ok(GclUmdComputeSubmitPayload {
        node_index: u32::from_le_bytes([buf[16], buf[17], buf[18], buf[19]]),
        flags: u32::from_le_bytes([buf[20], buf[21], buf[22], buf[23]]),
        cmd_gpu_va: u64::from_le_bytes([
            buf[24], buf[25], buf[26], buf[27], buf[28], buf[29], buf[30], buf[31],
        ]),
        cmd_bytes: u64::from_le_bytes([
            buf[32], buf[33], buf[34], buf[35], buf[36], buf[37], buf[38], buf[39],
        ]),
        fence_value: u64::from_le_bytes([
            buf[40], buf[41], buf[42], buf[43], buf[44], buf[45], buf[46], buf[47],
        ]),
    })
}

pub fn encode_sync_fence(
    arg0: u32,
    payload: &GclUmdSyncFencePayload,
    out_buf: &mut [u8],
    out_written: &mut u32,
) -> u32 {
    let mut raw = [0u8; 24];
    raw[0..4].copy_from_slice(&payload.node_index.to_le_bytes());
    raw[4..8].copy_from_slice(&payload.wait_flags.to_le_bytes());
    raw[8..16].copy_from_slice(&payload.fence_value.to_le_bytes());
    raw[16..24].copy_from_slice(&payload.timeout_ns.to_le_bytes());
    encode_escape_packet(GCL_ESC_SYNC_FENCE, arg0, &raw, out_buf, out_written)
}

pub fn decode_sync_fence(buf: &[u8]) -> Result<GclUmdSyncFencePayload, u32> {
    let mut hdr = GclUmdEscapeHeader::zeroed();
    let rc = decode_escape_header(buf, &mut hdr);
    if rc != GCL_UMD_OK {
        return Err(rc);
    }
    if hdr.opcode != GCL_ESC_SYNC_FENCE {
        return Err(GCL_UMD_ERR_UNSUPPORTED);
    }
    if buf.len() < GCL_ESCAPE_SYNC_FENCE_BYTES as usize {
        return Err(GCL_UMD_ERR_BUFFER_TOO_SMALL);
    }
    Ok(GclUmdSyncFencePayload {
        node_index: u32::from_le_bytes([buf[16], buf[17], buf[18], buf[19]]),
        wait_flags: u32::from_le_bytes([buf[20], buf[21], buf[22], buf[23]]),
        fence_value: u64::from_le_bytes([
            buf[24], buf[25], buf[26], buf[27], buf[28], buf[29], buf[30], buf[31],
        ]),
        timeout_ns: u64::from_le_bytes([
            buf[32], buf[33], buf[34], buf[35], buf[36], buf[37], buf[38], buf[39],
        ]),
    })
}
