// SPDX-License-Identifier: GPL-2.0-only
//! GA102, R535.113.01. Two read-only RM_CONTROL payloads for the internal
//! subdevice. The caller validates the MQ, VRPC function, sequence and result.
//! Sources: Linux v7.3 nvkm/subdev/gsp/rm/r535/{ctrl,fifo}.c, nvrm/{ctrl,
//! fifo,engine}.h, nouveau/include/nvif/fifo.h.

const HEADER: usize = 24;
const TABLE: u32 = 0x2080_1112;
const METHODS: u32 = 0x2080_2a08;
const TABLE_BYTES: usize = 12 + 32 * 100;
const COPY0: u32 = 9;
const COPY9: u32 = 18;
const SW: u32 = 0x2c;

fn request(index: usize, [client, device, subdevice]: [u32; 3]) -> Option<(u32, usize)> {
    if matches!(client, 0 | u32::MAX)
        || matches!(device, 0 | u32::MAX)
        || matches!(subdevice, 0 | u32::MAX)
        || client == device
        || client == subdevice
        || device == subdevice
    {
        return None;
    }
    match index {
        0 => Some((TABLE, TABLE_BYTES)),
        1 => Some((METHODS, 4)),
        _ => None,
    }
}

/// Format rpc_gsp_rm_control_v03_00, without transport alignment padding.
/// nvkm_gsp_rm_ctrl_rd uses a zeroed parameter block even for the size query.
#[inline(never)]
pub(super) fn encode(index: usize, handles: [u32; 3], dst: &mut [u8]) -> Option<usize> {
    let (cmd, size) = request(index, handles)?;
    let len = HEADER + size;
    let (head, params) = dst.get_mut(..len)?.split_first_chunk_mut::<HEADER>()?;
    let fields = [handles[0], handles[2], cmd, 0, size as u32, 0];
    for (out, v) in head.as_chunks_mut::<4>().0.iter_mut().zip(fields) {
        *out = v.to_le_bytes();
    }
    params.fill(0);
    Some(len)
}

fn word(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        *bytes.get(offset..)?.first_chunk::<4>()?,
    ))
}

// Only keep scalar identities. No register addresses or names escape the
// decoder. At most 32 entries and 10 possible copy engines, no scratch array.
#[inline(never)]
pub(super) fn gr_runlist(data: &[u8]) -> Option<u32> {
    let (head, rows) = data.get(HEADER..)?.split_first_chunk::<12>()?;
    let entries = rows.as_chunks::<100>().0.get(..word(head, 4)? as usize)?;
    let mut gr = None;
    for row in entries {
        if word(row, 8)? == 1 {
            let id = word(row, 12)?;
            if id > 255 || gr.is_some() || matches!(word(row, 44)?, 0 | u32::MAX) {
                return None;
            }
            gr = Some(id);
        }
    }
    gr
}

#[inline(never)]
pub(super) fn gr_ce(data: &[u8], gr_rl: u32) -> Option<u32> {
    let (head, rows) = data.get(HEADER..)?.split_first_chunk::<12>()?;
    let entries = rows.as_chunks::<100>().0.get(..word(head, 4)? as usize)?;
    for row in entries {
        let kind = word(row, 8)?;
        if (COPY0..=COPY9).contains(&kind) && word(row, 12)? == gr_rl {
            return Some(kind - COPY0);
        }
    }
    None
}

#[inline(never)]
pub(super) fn media_engines(data: &[u8]) -> (Option<(u32, u32)>, Option<(u32, u32)>) {
    const RM_NVDEC0: u32 = 0x1d;
    const RM_NVDEC7: u32 = 0x24;
    const RM_NVENC0: u32 = 0x25;
    const RM_NVENC2: u32 = 0x27;
    let Some((head, rows)) = data.get(HEADER..).and_then(|s| s.split_first_chunk::<12>()) else {
        return (None, None);
    };
    let Some(n) = word(head, 4) else { return (None, None); };
    let Some(entries) = rows.as_chunks::<100>().0.get(..n as usize) else {
        return (None, None);
    };
    let mut nvdec: Option<(u32, u32)> = None;
    let mut nvenc: Option<(u32, u32)> = None;
    for row in entries {
        let Some(kind) = word(row, 8) else { continue };
        let Some(rl) = word(row, 12) else { continue };
        let Some(pri) = word(row, 44) else { continue };
        if rl > 255 || matches!(pri, 0 | u32::MAX) { continue; }
        if (RM_NVDEC0..=RM_NVDEC7).contains(&kind) {
            let inst = kind - RM_NVDEC0;
            if nvdec.map_or(true, |(best_i, _)| inst < best_i) {
                nvdec = Some((inst, rl));
            }
        } else if (RM_NVENC0..=RM_NVENC2).contains(&kind) {
            let inst = kind - RM_NVENC0;
            if nvenc.map_or(true, |(best_i, _)| inst < best_i) {
                nvenc = Some((inst, rl));
            }
        }
    }
    (nvdec, nvenc)
}
fn select(params: &[u8]) -> Option<[u32; 4]> {
    let (head, rows) = params.split_first_chunk::<12>()?;
    if word(head, 0)? != 0 || head[8] != 0 {
        return None; // nonzero baseIndex or bMore: incomplete topology
    }
    let n = word(head, 4)? as usize;
    let entries = rows.as_chunks::<100>().0.get(..n)?;
    let mut seen = 0u32;
    let mut count = 0;
    let mut engine = 0;
    let mut best = u32::MAX;
    for row in entries {
        let kind = word(row, 8)?; // ENGINE_INFO_TYPE_RM_ENGINE_TYPE
        if !(COPY0..=COPY9).contains(&kind) {
            continue;
        }
        let index = kind - COPY0;
        let bit = 1u32 << index;
        if seen & bit != 0 {
            return None;
        }
        seen |= bit;
        let id = word(row, 12)?; // ENGINE_INFO_TYPE_RUNLIST
        let pri = word(row, 44)?; // ENGINE_INFO_TYPE_RUNLIST_PRI_BASE
        if id > 255 || matches!(pri, 0 | u32::MAX) || !(1..=2).contains(&word(row, 80)?) {
            return None;
        }
        // NVKM skips SW and NVIF prefers non-GR runlists. The first GCL
        // probe further requires a dedicated CE: no shared runlist fallback.
        // r535_chan_ramfc_write binds the first engine on a runlist.
        let mut dedicated = true;
        for other in entries {
            let other_kind = word(other, 8)?;
            if other_kind != kind
                && other_kind != SW
                && (word(other, 12)? == id || word(other, 44)? == pri)
            {
                dedicated = false;
                break;
            }
        }
        if dedicated {
            count += 1;
            if id < best {
                best = id;
                engine = index;
            }
        }
    }
    (count != 0).then_some([count, engine, best, 0])
}

/// Commit a complete validated result only. An RM rejection returns its
/// status without interpreting response data or changing previous fields.
#[inline(never)]
pub(super) fn decode(
    index: usize,
    handles: [u32; 3],
    data: &[u8],
    fields: &mut [u32; 4],
) -> Option<u32> {
    let (cmd, size) = request(index, handles)?;
    let (head, params) = data.split_first_chunk::<HEADER>()?;
    let status = word(head, 12)?;
    let reported = word(head, 16)? as usize;
    if word(head, 0)? != handles[0]
        || word(head, 4)? != handles[2]
        || word(head, 8)? != cmd
        || word(head, 20)? != 0
    {
        return None;
    }
    if status != 0 && params.is_empty() && (reported == 0 || reported == size) {
        return Some(status);
    }
    if reported != size || params.len() != size {
        return None;
    }
    if status != 0 {
        return Some(status);
    }
    if index == 0 {
        *fields = select(params)?;
    } else {
        let size = word(params, 0)?;
        if !(1..=COPY9 - COPY0 + 1).contains(&fields[0])
            || fields[1] > COPY9 - COPY0
            || fields[2] > 255
            || fields[3] != 0
            || !(1..=65536).contains(&size)
        {
            return None;
        }
        fields[3] = size;
    }
    Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: [u32; 3] = [0x1111_1234, 0x2222_5678, 0x3333_abcd];
    const BEFORE: [u32; 4] = [0x1234; 4];

    fn put(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn fifo(rows: &[(u32, u32, u32)]) -> [u8; 3236] {
        let mut b = [0; 3236];
        put(&mut b, 0, H[0]);
        put(&mut b, 4, H[2]);
        put(&mut b, 8, 0x2080_1112);
        put(&mut b, 16, 3212);
        put(&mut b, 28, rows.len() as u32);
        for (i, &(rm, id, pri)) in rows.iter().enumerate() {
            put(&mut b, 44 + 100 * i, rm);
            put(&mut b, 48 + 100 * i, id);
            put(&mut b, 80 + 100 * i, pri);
            put(&mut b, 116 + 100 * i, 1);
        }
        b
    }

    fn method(size: u32) -> [u8; 28] {
        let mut b = [0; 28];
        put(&mut b, 0, H[0]);
        put(&mut b, 4, H[2]);
        put(&mut b, 8, 0x2080_2a08);
        put(&mut b, 16, 4);
        put(&mut b, 24, size);
        b
    }

    #[test]
    fn requests_target_internal_subdevice_and_clear_all_prefill() {
        let mut b = [0xa5; 4096];
        for (i, cmd, bytes) in [(0, 0x2080_1112, 3212), (1, 0x2080_2a08, 4)] {
            b.fill(0xa5);
            assert_eq!(encode(i, H, &mut b), Some(24 + bytes));
            let header = [H[0], H[2], cmd, 0, bytes as u32, 0].map(u32::to_le_bytes);
            assert_eq!(b[..24].as_chunks::<4>().0, header);
            assert!(b[24..24 + bytes].iter().all(|&x| x == 0));
            assert!(b[24 + bytes..].iter().all(|&x| x == 0xa5));
            b.fill(0xa5);
            assert_eq!(encode(i, H, &mut b[..23 + bytes]), None);
            assert_eq!(b, [0xa5; 4096]);
        }
    }

    #[test]
    fn invalid_identity_or_operation_does_not_change_storage() {
        let mut b = fifo(&[(9, 1, 0x400)]);
        let before = b;
        let mut fields = BEFORE;
        for (idx, handles) in [
            (2, H),
            (usize::MAX, H),
            (0, [0, 2, 3]),
            (0, [1, 1, 3]),
            (0, [1, 2, u32::MAX]),
            (0, [1, 2, 2]),
            (0, [1, 2, 1]),
        ] {
            assert_eq!(encode(idx, handles, &mut b), None);
            assert_eq!(decode(idx, handles, &b, &mut fields), None);
        }
        assert_eq!(b, before);
        assert_eq!(fields, BEFORE);
    }

    #[test]
    fn dedicated_ce_selection_is_order_independent_and_skips_sw() {
        let mut rows = [
            (9, 2, 0x9000),
            (12, 34, 0x7000),
            (18, 15, 0x6000),
            (1, 2, 0x9000),
            (0x2c, 15, 0x6000),
        ];
        for _ in 0..rows.len() {
            let mut fields = BEFORE;
            assert_eq!(decode(0, H, &fifo(&rows), &mut fields), Some(0));
            assert_eq!(fields, [2, 9, 15, 0]);
            assert_eq!(decode(1, H, &method(6144), &mut fields), Some(0));
            assert_eq!(fields, [2, 9, 15, 6144]);
            rows.rotate_left(1);
        }
    }

    #[test]
    fn exact_last_row_and_method_boundaries() {
        let mut rows = [(1, 0, 0x1000); 32];
        rows[31] = (9, 255, 0x2000);
        for size in [1, 65536] {
            let mut fields = [0; 4];
            assert_eq!(decode(0, H, &fifo(&rows), &mut fields), Some(0));
            assert_eq!(decode(1, H, &method(size), &mut fields), Some(0));
            assert_eq!(fields, [1, 0, 255, size]);
        }
        let mut fields = BEFORE;
        assert_eq!(decode(0, H, &fifo(&[(9, 0, 0x3000)]), &mut fields), Some(0));
        assert_eq!(fields, [1, 0, 0, 0]);
    }

    #[test]
    fn rejected_topologies_do_not_publish_partial_results() {
        let mut fields = BEFORE;
        for table in [
            fifo(&[]),
            fifo(&[(19, 1, 1)]),
            fifo(&[(9, 1, 1), (9, 2, 2)]),
            fifo(&[(9, 1, 1), (1, 1, 1)]),
            fifo(&[(10, 2, 2), (11, 3, 2)]),
            fifo(&[(10, 2, 2), (11, 2, 3)]),
        ] {
            assert_eq!(decode(0, H, &table, &mut fields), None);
        }
        for (offset, bad) in [
            (24, 1),
            (28, 33),
            (32, 1),
            (48, 256),
            (80, 0),
            (80, u32::MAX),
            (116, 0),
            (116, 3),
        ] {
            let mut table = fifo(&[(10, 2, 0x3000)]);
            put(&mut table, offset, bad);
            assert_eq!(decode(0, H, &table, &mut fields), None);
        }
        assert_eq!(fields, BEFORE);
    }

    #[test]
    fn malformed_control_replies_and_truncations_never_report_success() {
        let table = fifo(&[(9, 2, 0x9000)]);
        let method = method(0x100);
        let expected = [1, 0, 2, 0];
        let mut fields = expected;
        for (i, payload) in [(0, table.as_slice()), (1, method.as_slice())] {
            for n in 0..payload.len() {
                assert_eq!(decode(i, H, &payload[..n], &mut fields), None);
            }
            for off in [0, 4, 8, 16, 20] {
                let mut copy = payload.to_vec();
                copy[off] ^= 1;
                assert_eq!(decode(i, H, &copy, &mut fields), None);
            }
            let mut copy = payload.to_vec();
            copy.extend_from_slice(&[0; 4]);
            assert_eq!(decode(i, H, &copy, &mut fields), None);
            assert_eq!(decode(1 - i, H, payload, &mut fields), None);
        }
        assert_eq!(fields, expected);
    }

    #[test]
    fn rm_failure_keeps_status_but_ignores_body_and_checks_identity() {
        let mut table = fifo(&[]);
        let mut fields = BEFORE;
        put(&mut table, 12, 0x56);
        assert_eq!(decode(0, H, &table, &mut fields), Some(0x56));
        assert_eq!(decode(0, H, &table[..24], &mut fields), Some(0x56));
        put(&mut table, 16, 0);
        assert_eq!(decode(0, H, &table[..24], &mut fields), Some(0x56));
        assert_eq!(decode(0, H, &table, &mut fields), None);
        put(&mut table, 4, H[1]);
        assert_eq!(decode(0, H, &table[..24], &mut fields), None);
        assert_eq!(fields, BEFORE);
    }

    #[test]
    fn missing_route_repeated_method_and_invalid_sizes_fail_closed() {
        for expected in [
            [0; 4],
            [11, 1, 2, 0],
            [1, 10, 2, 0],
            [1, 1, 256, 0],
            [1, 1, 1, 4096],
        ] {
            let mut f = expected;
            assert_eq!(decode(1, H, &method(1), &mut f), None);
            assert_eq!(f, expected);
        }
        for size in [0, 65537, u32::MAX] {
            let mut f = [1, 2, 3, 0];
            assert_eq!(decode(1, H, &method(size), &mut f), None);
            assert_eq!(f, [1, 2, 3, 0]);
        }
    }
}
