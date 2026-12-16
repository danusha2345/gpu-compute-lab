// SPDX-License-Identifier: GPL-2.0-only
//! Decode the payload of R535 GSP_RUN_CPU_SEQUENCER (0x1002) without
//! executing any command. The caller checks the MQ and RPC headers first.
//! NVIDIA 535.113.01, src/nvidia/generated/g_rpc-structures.h
//! (rpc_run_cpu_sequencer_v17_00) and arch/nvalloc/common/inc/rmgspseq.h.

type Word = [u8; 4];
const SAVE_SLOTS: usize = 8;
const HEADER_WORDS: usize = 2 + SAVE_SLOTS;
// One R535 queue message, excluding the aligned MQ and RPC headers.
const MAX_DATA: usize = 16 * 4096 - 48 - 32;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Command {
    RegWrite {
        addr: u32,
        val: u32,
    },
    RegModify {
        addr: u32,
        mask: u32,
        val: u32,
    },
    RegPoll {
        addr: u32,
        mask: u32,
        val: u32,
        timeout: u32,
        error: u32,
    },
    DelayUs(u32),
    RegStore {
        addr: u32,
        index: u32,
    },
    CoreReset,
    CoreStart,
    CoreWaitForHalt,
    CoreResume,
}

/// Only the validated active words are retained. The register save area
/// and any spare capacity are opaque to the decoder.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) struct Program<'a> {
    active: &'a [Word],
}

impl<'a> Program<'a> {
    pub(crate) fn commands(self) -> impl Iterator<Item = Command> + 'a {
        let mut words = self.active.iter();
        core::iter::from_fn(move || next_command(&mut words))
    }
}

// Each opcode occupies one DWORD followed by its exact number of operands.
// Keep timeout and error as wire values, including the zero timeout sentinel.
fn next_command(words: &mut core::slice::Iter<'_, Word>) -> Option<Command> {
    let mut word = || words.next().copied().map(u32::from_le_bytes);
    Some(match word()? {
        0 => Command::RegWrite {
            addr: word()?,
            val: word()?,
        },
        1 => Command::RegModify {
            addr: word()?,
            mask: word()?,
            val: word()?,
        },
        2 => Command::RegPoll {
            addr: word()?,
            mask: word()?,
            val: word()?,
            timeout: word()?,
            error: word()?,
        },
        3 => Command::DelayUs(word()?),
        4 => {
            let addr = word()?;
            let index = word()?;
            if index >= SAVE_SLOTS as u32 {
                return None;
            }
            Command::RegStore { addr, index }
        }
        5 => Command::CoreReset,
        6 => Command::CoreStart,
        7 => Command::CoreWaitForHalt,
        8 => Command::CoreResume,
        _ => return None,
    })
}

/// Validate every command before exposing the first one. The NVIDIA
/// kgspExecuteSequencerBuffer_IMPL check requires cmdIndex < bufferSizeDWord.
/// Accept exactly the active prefix or an entire capacity-sized allocation.
pub(crate) fn decode(data: &[u8]) -> Option<Program<'_>> {
    let (words, trailing) = data.as_chunks::<4>();
    if data.len() > MAX_DATA || !trailing.is_empty() {
        return None;
    }
    let (header, body) = words.split_first_chunk::<HEADER_WORDS>()?;
    let capacity = u32::from_le_bytes(header[0]) as usize;
    let used = u32::from_le_bytes(header[1]) as usize;
    if capacity == 0 || used >= capacity || (body.len() != used && body.len() != capacity) {
        return None;
    }

    let active = body.get(..used)?;
    let mut cursor = active.iter();
    while !cursor.as_slice().is_empty() {
        next_command(&mut cursor)?;
    }
    Some(Program { active })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(capacity: u32, used: u32, body: &[u32]) -> Vec<u8> {
        // Nonzero save slots must never be interpreted as instructions.
        let mut bytes = vec![0xa5; 40];
        bytes[..4].copy_from_slice(&capacity.to_le_bytes());
        bytes[4..8].copy_from_slice(&used.to_le_bytes());
        for word in body {
            bytes.extend(word.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn all_nine_opcodes_are_packed_and_repeatable() {
        use Command::*;
        let words = [
            0,
            0x10,
            0x1234_5678,
            1,
            0x20,
            0xf0,
            0x50,
            2,
            0x30,
            3,
            1,
            0,
            2,
            3,
            27,
            4,
            0x40,
            7,
            5,
            6,
            7,
            8,
        ];
        let expected = [
            RegWrite {
                addr: 0x10,
                val: 0x1234_5678,
            },
            RegModify {
                addr: 0x20,
                mask: 0xf0,
                val: 0x50,
            },
            RegPoll {
                addr: 0x30,
                mask: 3,
                val: 1,
                timeout: 0,
                error: 2,
            },
            DelayUs(27),
            RegStore {
                addr: 0x40,
                index: 7,
            },
            CoreReset,
            CoreStart,
            CoreWaitForHalt,
            CoreResume,
        ];
        let mut unaligned = vec![0];
        unaligned.extend(payload(24, 22, &words));
        let compact = decode(&unaligned[1..]).unwrap();
        let mut full = payload(24, 22, &words);
        full.extend([0xff; 8]);
        assert_eq!(decode(&full), Some(compact));
        assert_eq!(compact.commands().collect::<Vec<_>>(), expected);
        assert_eq!(compact.commands().count(), 9);
    }

    #[test]
    fn incomplete_or_ambiguous_payloads_are_rejected() {
        let valid = payload(4, 2, &[3, 0]);
        for end in 0..valid.len() {
            assert_eq!(decode(&valid[..end]), None);
        }
        for (capacity, used, actual) in [
            (0, 0, 0),
            (2, 2, 2),
            (1, 2, 2),
            (4, 2, 3),
            (4, 2, 5),
            (u32::MAX, u32::MAX - 1, 2),
        ] {
            assert_eq!(decode(&payload(capacity, used, &vec![5; actual])), None);
        }
        let empty = payload(1, 0, &[]);
        assert_eq!(decode(&empty).unwrap().commands().next(), None);
        let compact = payload(u32::MAX, 1, &[6]);
        assert_eq!(decode(&compact).unwrap().commands().count(), 1);
    }

    #[test]
    fn invalid_suffix_rejects_the_whole_program() {
        for opcode in [9, 0x100, u32::MAX] {
            assert_eq!(decode(&payload(3, 2, &[8, opcode])), None);
        }
        for slot in [8, u32::MAX] {
            assert_eq!(decode(&payload(5, 4, &[5, 4, 0, slot])), None);
        }
        for (opcode, arguments) in [(0, 2), (1, 3), (2, 5), (3, 1), (4, 2)] {
            let body = [5, opcode, 0, 0, 0, 0, 0, 0];
            for count in 0..arguments {
                // A complete-looking command in capacity padding must not
                // supply missing operands from beyond cmdIndex.
                assert_eq!(decode(&payload(8, 2 + count, &body)), None);
            }
        }
    }

    #[test]
    fn bounded_by_actual_message_size() {
        let mut data = payload(16_354, 1, &[7]);
        data.resize(65_456, 0xff);
        assert_eq!(decode(&data).unwrap().commands().count(), 1);
        data[..4].copy_from_slice(&16_355u32.to_le_bytes());
        data.extend([0; 4]);
        assert_eq!(decode(&data), None);
    }
}
