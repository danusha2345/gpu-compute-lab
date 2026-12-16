// SPDX-License-Identifier: GPL-2.0-only
//! SET_REGISTRY (73) payload for R535.113.01. No RPC envelope or device I/O.
//! Layout follows NVIDIA src/nvidia/generated/g_os_nvoc.h:224-245 and
//! Nouveau v6.14 r535.c:1256-1296 (build_registry). All descriptors precede
//! the packed key/value bytes. Offsets are relative to the table's start.

const HEADER: usize = 8;
const RECORD: usize = 16;
const MAX_BYTES: usize = 16 * 4096 - 48 - 32; // One unfragmented GSP RPC.
const MAX_ENTRIES: usize = 64; // Local bound on pairwise key comparisons.
const DWORD: u32 = 1;
const BINARY: u32 = 2;
const STRING: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))] // The cold profile currently uses DWORDs only.
pub(crate) enum Value<'a> {
    Dword(u32),
    Text(&'a str),
    Binary(&'a [u8]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entry<'a> {
    pub key: &'a str,
    pub value: Value<'a>,
}

/// Local profile: 1..=64 distinct printable ASCII keys (no spaces), 63
/// bytes per key plus NUL as in Nouveau. NVIDIA's Unix key lookup folds
/// ASCII case. Text must contain neither embedded NUL nor other ASCII controls.
/// Empty strings and binary values are representable. Skip an empty table.
pub(crate) fn encoded_len(entries: &[Entry<'_>]) -> Option<usize> {
    if entries.is_empty() || entries.len() > MAX_ENTRIES {
        return None;
    }
    let mut size = HEADER + RECORD * entries.len();
    for (i, entry) in entries.iter().enumerate() {
        let key = entry.key;
        if !(1..64).contains(&key.len())
            || !key.as_bytes().iter().all(u8::is_ascii_graphic)
            || entries
                .get(..i)?
                .iter()
                .any(|e| e.key.eq_ignore_ascii_case(key))
        {
            return None;
        }
        size += key.len() + 1;
        let extra = match entry.value {
            Value::Dword(_) => 0,
            Value::Binary(bytes) => bytes.len(),
            Value::Text(text) => text.len().checked_add(1)?,
        };
        size = size.checked_add(extra)?;
        // Bound total text scanning before inspecting any caller-supplied string.
        if size > MAX_BYTES {
            return None;
        }
        if let Value::Text(text) = entry.value
            && text.as_bytes().iter().any(u8::is_ascii_control)
        {
            return None;
        }
    }
    Some(size)
}

fn put(out: &mut [u8], offset: usize, word: u32) -> Option<()> {
    *out.get_mut(offset..)?.first_chunk_mut()? = word.to_le_bytes();
    Some(())
}

fn append(out: &mut [u8], offset: usize, bytes: &[u8], terminate: bool) -> Option<usize> {
    let end = offset.checked_add(bytes.len())?;
    for (dst, src) in out.get_mut(offset..end)?.iter_mut().zip(bytes) {
        *dst = *src;
    }
    if terminate {
        *out.get_mut(end)? = 0;
        Some(end + 1)
    } else {
        Some(end)
    }
}

/// Preflight every entry and the destination before touching any bytes.
/// Only the returned prefix belongs to this table. No inter-record padding.
pub(crate) fn encode(out: &mut [u8], entries: &[Entry<'_>]) -> Option<usize> {
    let size = encoded_len(entries)?;
    let out = out.get_mut(..size)?;
    put(out, 0, size as u32)?;
    put(out, 4, entries.len() as u32)?;
    let mut cursor = HEADER + RECORD * entries.len();
    for (i, entry) in entries.iter().enumerate() {
        let record = HEADER + RECORD * i;
        put(out, record, cursor as u32)?;
        cursor = append(out, cursor, entry.key.as_bytes(), true)?;
        let offset = cursor as u32;
        let (kind, data, length) = match entry.value {
            Value::Dword(value) => (DWORD, value, 4),
            Value::Text(text) => {
                cursor = append(out, cursor, text.as_bytes(), true)?;
                (STRING, offset, text.len() + 1)
            }
            Value::Binary(bytes) => {
                cursor = append(out, cursor, bytes, false)?;
                (BINARY, offset, bytes.len())
            }
        };
        // NvU8 type followed by three zero bytes of ABI padding.
        put(out, record + 4, kind)?;
        put(out, record + 8, data)?;
        put(out, record + 12, length as u32)?;
    }
    Some(cursor)
}

fn word(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*data.get(offset..)?.first_chunk()?))
}

/// Read the descriptor array and blob as two independent streams. No
/// offset or length from the wire is ever used as a slice index.
fn verify(data: &[u8], entries: &[Entry<'_>]) -> Option<()> {
    if word(data, 0)? as usize != data.len() || word(data, 4)? as usize != entries.len() {
        return None;
    }
    let (records, mut tail) = data
        .get(HEADER..)?
        .split_at_checked(entries.len() * RECORD)?;
    for (record, entry) in records.as_chunks::<RECORD>().0.iter().zip(entries) {
        if word(record, 0)? as usize != data.len() - tail.len() {
            return None;
        }
        tail = tail
            .strip_prefix(entry.key.as_bytes())?
            .strip_prefix(&[0])?;
        let kind = word(record, 4)?; // Reject nonzero padding too.
        let value = word(record, 8)?;
        let length = word(record, 12)? as usize;
        if let Value::Dword(n) = entry.value {
            if (kind, value, length) != (DWORD, n, 4) {
                return None;
            }
            continue;
        }
        if value as usize != data.len() - tail.len() {
            return None;
        }
        let before = tail.len();
        tail = match (kind, entry.value) {
            (BINARY, Value::Binary(bytes)) => tail.strip_prefix(bytes)?,
            (STRING, Value::Text(text)) => {
                tail.strip_prefix(text.as_bytes())?.strip_prefix(&[0])?
            }
            _ => return None,
        };
        if length != before - tail.len() {
            return None;
        }
    }
    tail.is_empty().then_some(())
}

/// Check the exact unpadded payload, including order, offsets and all NULs.
pub(crate) fn matches(data: &[u8], entries: &[Entry<'_>]) -> bool {
    encoded_len(entries) == Some(data.len()) && verify(data, entries).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULTS: [Entry<'static>; 2] = [
        Entry {
            key: "RMSecBusResetEnable",
            value: Value::Dword(1),
        },
        Entry {
            key: "RMForcePcieConfigSave",
            value: Value::Dword(1),
        },
    ];

    #[test]
    fn nouveau_r535_defaults_have_two_adjacent_descriptors() {
        // r535.c:1340-1343. This fixture never applies either setting.
        let golden = b"\x52\0\0\0\x02\0\0\0\
                       \x28\0\0\0\x01\0\0\0\x01\0\0\0\x04\0\0\0\
                       \x3c\0\0\0\x01\0\0\0\x01\0\0\0\x04\0\0\0\
                       RMSecBusResetEnable\0RMForcePcieConfigSave\0";
        assert_eq!(encoded_len(&DEFAULTS), Some(82));
        let mut out = [0xa5; 89];
        assert_eq!(encode(&mut out[1..], &DEFAULTS), Some(82));
        assert_eq!(&out[1..83], golden);
        assert_eq!(out[0], 0xa5);
        assert_eq!(&out[83..], &[0xa5; 6]);
        assert!(matches(golden, &DEFAULTS));
        assert!(!matches(golden, &[DEFAULTS[1], DEFAULTS[0]]));
    }

    #[test]
    fn mixed_values_are_byte_packed_and_every_byte_is_checked() {
        let entries = [
            Entry {
                key: "A",
                value: Value::Dword(0xfedc_ba98),
            },
            Entry {
                key: "BC",
                value: Value::Binary(&[0, 0xff, 7]),
            },
            Entry {
                key: "D",
                value: Value::Text("Hi"),
            },
        ];
        let mut out = [0xa5; 70];
        assert_eq!(encode(&mut out, &entries), Some(69));
        let words: Vec<u32> = out[..56]
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_le_bytes)
            .collect();
        assert_eq!(
            words,
            [69, 3, 56, 1, 0xfedc_ba98, 4, 58, 2, 61, 3, 64, 3, 66, 3]
        );
        assert_eq!(&out[56..69], b"A\0BC\0\0\xff\x07D\0Hi\0");
        assert!(!matches(&out, &entries));
        let payload = &mut out[..69];
        assert!(matches(payload, &entries));
        for i in 0..payload.len() {
            assert!(!matches(&payload[..i], &entries));
            payload[i] ^= 0x80;
            assert!(!matches(payload, &entries));
            payload[i] ^= 0x80;
        }
    }

    #[test]
    fn rejected_entries_and_short_storage_never_modify_output() {
        let entry = |key| Entry {
            key,
            value: Value::Dword(0),
        };
        let mut out = [0xbc; 128];
        for entries in [
            &[][..],
            &[entry("")],
            &[entry("A\0B")],
            &[entry("bad key")],
            &[entry(&"a".repeat(64))],
            &[entry("Good"), entry("gOoD")],
            &[
                entry("OK"),
                Entry {
                    key: "K",
                    value: Value::Text("bad\0value"),
                },
            ],
            &[
                entry("OK"),
                Entry {
                    key: "K",
                    value: Value::Text("bad\nvalue"),
                },
            ],
        ] {
            assert_eq!(encoded_len(entries), None);
            assert_eq!(encode(&mut out, entries), None);
            assert!(!matches(&out, entries));
        }
        for n in 0..82 {
            assert_eq!(encode(&mut out[..n], &DEFAULTS), None);
        }
        assert_eq!(out, [0xbc; 128]);
    }

    #[test]
    fn entry_key_and_single_packet_limits_and_empty_values() {
        let keys: Vec<String> = (0..=64).map(|i| format!("{i:063}")).collect();
        let entries: Vec<_> = keys
            .iter()
            .map(|key| Entry {
                key,
                value: Value::Text(""),
            })
            .collect();
        let mut out = vec![0x5a; MAX_BYTES + 8];
        assert_eq!(encode(&mut out, &entries), None);
        let n = encode(&mut out, &entries[..64]).unwrap();
        assert!(matches(&out[..n], &entries[..64]));
        let blob = vec![0xa5; MAX_BYTES - 26 + 1];
        for size in [0, 4095, MAX_BYTES - 26] {
            let binary = [Entry {
                key: "B",
                value: Value::Binary(&blob[..size]),
            }];
            assert_eq!(encode(&mut out, &binary), Some(26 + size));
            assert!(matches(&out[..26 + size], &binary));
        }
        let saved = out.clone();
        let too_big = [Entry {
            key: "B",
            value: Value::Binary(&blob),
        }];
        assert_eq!(encode(&mut out, &too_big), None);
        assert_eq!(out, saved);
    }
}
