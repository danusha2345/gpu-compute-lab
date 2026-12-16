//! Conflux Octopus multi_eval conformance, stopping before DAG/Hashimoto.
//! CPU prepares header-dependent points. Vulkan generates SipHash
//! coefficients, evaluates all polynomials and computes the FNV results.
use gpu_compute_lab::{
    ComputeQueue,
    driver::{Adapter, Backend},
    vulkan::Queue,
};
use sha2::{Digest, Sha256};
use std::fmt::Write;

const MOD: u64 = 1_032_193;
const WORDS: usize = 32 * 64;
const SPIRV: &[u8] = include_bytes!("shaders/cfx.spv");

struct Vector {
    header: [u8; 32],
    base: u64,
    sha256: &'static str,
}

// Oracle: algo_cfx::multi_eval from danusha-multiminer/workers/algo-cfx,
// src/lib.rs SHA-256 aac5bb1b9baa8f6167fdd74008ecafd5ca4e079ab1c94059d3ddb2bf6393f3f6.
// Hash 32 records in nonce order: thread_result (u64 LE), res_buf (32 u32 LE).
fn vectors() -> [Vector; 3] {
    [
        Vector {
            header: [0; 32],
            base: 0,
            sha256: "5341b0801e6aaab1c70cc67a1de6127676bf610886ac38432d800db483c51cae",
        },
        Vector {
            header: std::array::from_fn(|i| i as u8),
            base: 0x0123_4567_89ab_cde0,
            sha256: "256a725008e2f28ca788524c096db1a1b5fda1267af1cdc8e42f4df37e46f522",
        },
        Vector {
            header: std::array::from_fn(|i| (73 * i + 0xb1) as u8),
            base: u64::MAX - 31,
            sha256: "f5c3f74741562831b702e4b53025948cdb73f847784c9e9984e6eb7413570c53",
        },
    ]
}

fn parameter(h: u64) -> u64 {
    let mut exp = h % (MOD - 2) + 1;
    loop {
        let (mut a, mut b) = (exp, MOD - 1);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        if a == 1 {
            break;
        }
        exp /= a;
    }
    let (mut value, mut power) = (1, 11);
    while exp != 0 {
        if exp & 1 != 0 {
            value = value * power % MOD;
        }
        power = power * power % MOD;
        exp >>= 1;
    }
    value
}

fn parameters(header: &[u8; 32]) -> [u64; 4] {
    let [h0, h1, mut h2, h3] =
        std::array::from_fn(|i| u64::from_le_bytes(header.as_chunks::<8>().0[i]));
    let (a, b, w) = (parameter(h0), parameter(h1), parameter(h3));
    loop {
        let c = parameter(h2);
        if 4 * a * c % MOD != b * b % MOD {
            return [a, b, c, w];
        }
        h2 = h2.wrapping_add(1);
    }
}

fn prepare(v: &Vector) -> ([u32; 256], [u32; WORDS]) {
    let mut table = [0; 256];
    for (i, &word) in v.header.as_chunks::<4>().0.iter().enumerate() {
        table[i] = u32::from_le_bytes(word);
    }
    table[8] = v.base as u32;
    table[9] = (v.base >> 32) as u32;
    let [a, b, c, w] = parameters(&v.header);
    let mut points = [0; WORDS];
    let mut z = 1;
    // Octopus point k = nonce lane + 32 * evaluation index.
    for k in 0..1024 {
        points[(k % 32) * 64 + k / 32] = (((a * z + b) % MOD * z + c) % MOD) as u32;
        z = z * w % MOD;
    }
    (table, points)
}

fn verify(v: &Vector, output: &[u32; WORDS]) -> Result<(), String> {
    let mut hash = Sha256::new();
    for (lane, record) in output.as_chunks::<64>().0.iter().enumerate() {
        let (values, prefixes) = record.split_at(32);
        let mut h = 0u64;
        for (i, pair) in values.as_chunks::<2>().0.iter().enumerate() {
            for &x in pair {
                h = h.wrapping_mul(0x0100_0193) ^ u64::from(x);
            }
            if prefixes[2 * i..2 * i + 2] != [h as u32, (h >> 32) as u32] {
                return Err(format!(
                    "Octopus FNV mismatch at nonce {:016x}, pair {i}",
                    v.base + lane as u64
                ));
            }
        }
        for &word in prefixes[30..].iter().chain(values) {
            hash.update(word.to_le_bytes());
        }
    }
    let mut digest = String::new();
    for b in hash.finalize() {
        write!(digest, "{b:02x}").unwrap();
    }
    if digest != v.sha256 {
        return Err(format!(
            "Octopus mismatch at base {:016x}: {digest} != {}",
            v.base, v.sha256
        ));
    }
    println!(
        "PASS cfx multi_eval base={:016x} nonces=32 sha256={digest}",
        v.base
    );
    Ok(())
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [target] = args.as_slice() else {
        return Err("usage: cfx <PCI> | cfx --software".into());
    };
    // SAFETY: checked-in cfx.comp matches the three-binding ABI. Each invocation
    // accesses only its own input/output word, a bounded table and shared
    // workgroup arrays synchronized by barriers. We dispatch complete groups.
    let mut queue = unsafe {
        if target == "--software" {
            Queue::software_with_spirv(WORDS, SPIRV)?
        } else {
            Adapter::select(target, Some(Backend::Vulkan))?.vulkan_with_spirv(WORDS, SPIRV)?
        }
    };
    queue.set_group(64)?;
    for v in vectors() {
        let (table, mut data) = prepare(&v);
        queue.set_table(&table)?;
        queue.execute(&mut data, 1)?;
        verify(&v, &data)?;
    }
    println!(
        "PASS cfx stage=multi_eval nonces=96 evaluations=3072 {}",
        queue.info()
    );
    Ok(())
}

#[test]
fn octopus_header_parameters() {
    let expected = [
        [11; 4],
        [790237, 757241, 710457, 348939],
        [563137, 575548, 357496, 513899],
    ];
    for (v, answer) in vectors().iter().zip(expected) {
        assert_eq!(parameters(&v.header), answer);
        let (_, x) = prepare(v);
        assert!(x.iter().all(|&i| u64::from(i) < MOD));
    }
}

#[test]
fn octopus_verifier_rejects_stale_and_corrupt_records() {
    let mut out = [0; WORDS];
    let vector = &vectors()[2];
    // A zero output is internally FNV-consistent, but fails the oracle.
    assert!(
        verify(vector, &out)
            .unwrap_err()
            .contains("Octopus mismatch")
    );
    out[WORDS - 1] = 1;
    assert!(
        verify(vector, &out)
            .unwrap_err()
            .contains("ffffffffffffffff, pair 15")
    );
}
