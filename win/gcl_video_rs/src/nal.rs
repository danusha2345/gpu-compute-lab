//! Annex-B NAL unit scanner, SPS/PPS fast-path classifiers, and row-slice header validator.
//! Matches `win/gcl_kmdf/gcl_nvcuvid.c` bit-for-bit.

use crate::bitstream::{BitReader, ebsp_to_rbsp};

pub const ROW_SPS_PREFIX: [u8; 5] = [0x67, 0x42, 0xc0, 0x33, 0xda];
pub const ROW_PPS_BYTES: [u8; 4] = [0x68, 0xce, 0x3e, 0x80];

/// Finds the next Annex-B NAL unit starting at or after `start`.
/// Returns `(sc_pos, nal_start, next_pos, nal_type)`.
pub fn find_next_nal(buf: &[u8], start: usize) -> Option<(usize, usize, usize, u8)> {
    let len = buf.len();
    let mut i = start;
    while i + 4 <= len {
        let sc_len = if buf[i] == 0 && buf[i + 1] == 0 && buf[i + 2] == 1 {
            3usize
        } else if i + 4 < len
            && buf[i] == 0
            && buf[i + 1] == 0
            && buf[i + 2] == 0
            && buf[i + 3] == 1
        {
            4usize
        } else {
            i += 1;
            continue;
        };
        let nal_start = i + sc_len;
        let mut next = nal_start + 1;
        while next + 3 <= len {
            if buf[next] == 0
                && buf[next + 1] == 0
                && (buf[next + 2] == 1
                    || (next + 3 < len && buf[next + 2] == 0 && buf[next + 3] == 1))
            {
                break;
            }
            next += 1;
        }
        if next + 3 > len {
            next = len;
        }
        let nal_type = buf[nal_start] & 0x1f;
        return Some((i, nal_start, next, nal_type));
    }
    None
}

/// Checks whether an SPS NAL matches GCL's Baseline L5.1 POC-mode-2 prefix.
#[inline]
pub fn is_row_sps(nal_bytes: &[u8]) -> bool {
    nal_bytes.len() >= ROW_SPS_PREFIX.len() && nal_bytes[..ROW_SPS_PREFIX.len()] == ROW_SPS_PREFIX
}

/// Parses a PPS NAL (starting at `0x68`) -> `(cabac, is_row_pps)`.
pub fn parse_pps_info(nal_bytes: &[u8]) -> (bool, bool) {
    let is_row = nal_bytes == ROW_PPS_BYTES;
    if nal_bytes.len() <= 1 {
        return (false, is_row);
    }
    let payload = &nal_bytes[1..];
    let capped = if payload.len() > 64 {
        &payload[..64]
    } else {
        payload
    };
    let mut rbsp = [0u8; 64];
    let rd = ebsp_to_rbsp(capped, &mut rbsp);
    let mut br = BitReader::new(&rbsp[..rd]);
    let _ = br.ue();
    let _ = br.ue();
    let cabac = br.get1() != 0;
    (cabac, is_row)
}

/// Validates a row-slice EBSP payload header (starting right after the NAL header byte).
pub fn check_row_slice_hdr(ebsp: &[u8], nal_hdr: u8, expected_first_mb: u32) -> bool {
    if nal_hdr != 0x65 && nal_hdr != 0x41 {
        return false;
    }
    let capped = if ebsp.len() > 16 { &ebsp[..16] } else { ebsp };
    let mut rbsp = [0u8; 16];
    let n = ebsp_to_rbsp(capped, &mut rbsp);
    let mut br = BitReader::new(&rbsp[..n]);
    if br.ue() != expected_first_mb {
        return false;
    }
    let stype = br.ue();
    let type_ok = if nal_hdr == 0x65 {
        stype == 2 || stype == 7
    } else {
        stype == 0 || stype == 5
    };
    type_ok && br.ue() == 0
}

/// Validates an entire GCL multi-row H.264 frame (`gcl_nvcuvid.c::gcl_row_frame`).
#[allow(clippy::too_many_arguments)]
pub fn validate_row_frame(
    row_sps: bool,
    row_pps: bool,
    cabac: bool,
    mb_w: i32,
    mb_h: i32,
    buf: &[u8],
    end: u32,
    offs: &[u32],
) -> bool {
    if !row_sps || !row_pps || cabac || mb_w <= 0 || mb_h <= 0 || offs.len() != mb_h as usize {
        return false;
    }
    if (end as usize) > buf.len() {
        return false;
    }
    for (r, &off) in offs.iter().enumerate() {
        let limit = if r + 1 < offs.len() { offs[r + 1] } else { end };
        if limit > end || off >= limit || limit - off < 6 {
            return false;
        }
        let mut pos = off as usize;
        let lim = limit as usize;
        pos += if buf[pos + 2] == 1 { 3 } else { 4 };
        let hdr = buf[pos];
        pos += 1;
        let expected_mb = (r as u32).saturating_mul(mb_w as u32);
        if !check_row_slice_hdr(&buf[pos..lim], hdr, expected_mb) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::h264::{encode_p_row_slice, encode_row_slice, write_sps_pps};

    #[test]
    fn find_next_nal_3_and_4_byte_startcodes() {
        let stream = [
            0u8, 0, 0, 1, 0x67, 0x42, 0xc0, 0x33, 0xda, 0xaa, 0, 0, 1, 0x68, 0xce, 0x3e, 0x80,
            0, 0, 0, 1, 0x65, 0x88, 0x80,
        ];
        let n1 = find_next_nal(&stream, 0).unwrap();
        assert_eq!(n1, (0, 4, 10, 7));
        let n2 = find_next_nal(&stream, n1.2).unwrap();
        assert_eq!(n2, (10, 13, 17, 8));
        let n3 = find_next_nal(&stream, n2.2).unwrap();
        assert_eq!(n3, (17, 21, stream.len(), 5));
        assert_eq!(find_next_nal(&stream, n3.2), None);
    }

    #[test]
    fn find_next_nal_skips_garbage_and_short() {
        assert_eq!(find_next_nal(&[], 0), None);
        assert_eq!(find_next_nal(&[0, 0, 1], 0), None);
        let stream = [0xffu8, 0xaa, 0, 0, 1, 0x41, 0x9a];
        assert_eq!(find_next_nal(&stream, 0), Some((2, 5, 7, 1)));
    }

    #[test]
    fn row_sps_and_pps_classifiers() {
        let mut buf = [0u8; 256];
        let used = write_sps_pps(&mut buf, 1280, 720, 30, 1);
        let sps = find_next_nal(&buf[..used], 0).unwrap();
        assert!(is_row_sps(&buf[sps.1..sps.2]));
        assert!(!is_row_sps(&[0x67, 0x64, 0x00, 0x1f, 0xac]));

        let pps = find_next_nal(&buf[..used], sps.2).unwrap();
        assert_eq!(parse_pps_info(&buf[pps.1..pps.2]), (false, true));
        // Synthetic PPS with entropy_coding_mode_flag=1 (CABAC): ue(0)=1, ue(0)=1, cabac=1 -> 0b1110_0000
        assert_eq!(parse_pps_info(&[0x68, 0xe0]), (true, false));
    }

    #[test]
    fn row_slice_hdr_validation_i_and_p() {
        let mut y_ac = [0i16; 4 * 256];
        let y_dc = [2048i16; 4 * 16];
        let mut uv_ac = [0i16; 4 * 128];
        let uv_dc = [2048i16; 4 * 8];
        let mut ibs = [0u8; 256];
        let in_ = encode_row_slice(
            &mut ibs,
            &mut y_ac,
            &y_dc,
            &mut uv_ac,
            &uv_dc,
            None,
            None,
            2,
            0,
            24,
            1,
        );
        assert!(check_row_slice_hdr(&ibs[5..in_], ibs[4], 0));
        assert!(!check_row_slice_hdr(&ibs[5..in_], ibs[4], 2));
        assert!(!check_row_slice_hdr(&ibs[5..in_], 0x41, 0));

        let mode = [1u8, 1u8];
        let mut pbs = [0u8; 256];
        let pn = encode_p_row_slice(
            &mut pbs,
            &mut y_ac,
            &y_dc,
            &mut uv_ac,
            &uv_dc,
            None,
            None,
            Some(&mode),
            None,
            2,
            0,
            24,
            1,
        );
        assert!(check_row_slice_hdr(&pbs[5..pn], pbs[4], 0));
        assert!(!check_row_slice_hdr(&pbs[5..pn], 0x65, 0));
        assert!(!check_row_slice_hdr(&[], 0x01, 0));

        // Full 2-row frame validation
        let mut frame = [0u8; 512];
        frame[..in_].copy_from_slice(&ibs[..in_]);
        let r1 = encode_row_slice(
            &mut frame[in_..],
            &mut y_ac,
            &y_dc,
            &mut uv_ac,
            &uv_dc,
            None,
            None,
            2,
            1,
            24,
            1,
        );
        let offs = [0u32, in_ as u32];
        let end = (in_ + r1) as u32;
        assert!(validate_row_frame(true, true, false, 2, 2, &frame[..end as usize], end, &offs));
        assert!(!validate_row_frame(true, true, true, 2, 2, &frame[..end as usize], end, &offs));
        assert!(!validate_row_frame(true, true, false, 2, 3, &frame[..end as usize], end, &offs));
    }
}
