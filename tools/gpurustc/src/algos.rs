//! Canonical 7 Rust-subset algorithms for bit-exact verification + 4,096-function
//! (~100K+ LOC) benchmark source generator with ground-truth Rust evaluators.

pub const VERIFY_SOURCE: &str = r#"
pub fn fib_iter(n: u64) -> u64 {
    let mut a: u64 = 0;
    let mut b: u64 = 1;
    let mut i: u64 = 0;
    while i < n {
        let t: u64 = a + b;
        a = b;
        b = t;
        i = i + 1;
    }
    return a;
}

pub fn gcd_euclid(a: u64, b: u64) -> u64 {
    let mut x: u64 = a;
    let mut y: u64 = b;
    while y != 0 {
        let t: u64 = x % y;
        x = y;
        y = t;
    }
    return x;
}

pub fn collatz_steps(n: u64) -> u64 {
    let mut x: u64 = n;
    let mut steps: u64 = 0;
    while x > 1 {
        if (x & 1) == 0 {
            x = x >> 1;
        } else {
            x = x * 3 + 1;
        }
        steps = steps + 1;
    }
    return steps;
}

pub fn fnv1a_step(h: u64, x: u64) -> u64 {
    let mut hash: u64 = h;
    let mut v: u64 = x;
    let prime: u64 = 0x100000001b3;
    let mut i: u64 = 0;
    while i < 8 {
        let b: u64 = v & 0xff;
        hash = hash ^ b;
        hash = hash * prime;
        v = v >> 8;
        i = i + 1;
    }
    return hash;
}

pub fn xorshift64_rounds(seed: u64, rounds: u64) -> u64 {
    let mut x: u64 = seed;
    let mut i: u64 = 0;
    while i < rounds {
        x = x ^ (x << 13);
        x = x ^ (x >> 7);
        x = x ^ (x << 17);
        i = i + 1;
    }
    return x;
}

pub fn is_prime(n: u64) -> u64 {
    if n < 2 {
        return 0;
    }
    if n == 2 {
        return 1;
    }
    if (n & 1) == 0 {
        return 0;
    }
    let mut d: u64 = 3;
    while d * d <= n {
        if (n % d) == 0 {
            return 0;
        }
        d = d + 2;
    }
    return 1;
}

pub fn int_sqrt(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut lo: u64 = 1;
    let mut hi: u64 = n;
    if hi > 0xffffffff {
        hi = 0xffffffff;
    }
    let mut ans: u64 = 0;
    while lo <= hi {
        let mid: u64 = lo + ((hi - lo) >> 1);
        if mid <= n / mid {
            ans = mid;
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    return ans;
}
"#;

pub fn ref_fib_iter(n: u64) -> u64 {
    let mut a: u64 = 0;
    let mut b: u64 = 1;
    let mut i: u64 = 0;
    while i < n {
        let t = a.wrapping_add(b);
        a = b;
        b = t;
        i += 1;
    }
    a
}

pub fn ref_gcd_euclid(a: u64, b: u64) -> u64 {
    let mut x = a;
    let mut y = b;
    while y != 0 {
        let t = x % y;
        x = y;
        y = t;
    }
    x
}

pub fn ref_collatz_steps(n: u64) -> u64 {
    let mut x = n;
    let mut steps = 0;
    while x > 1 {
        if (x & 1) == 0 {
            x >>= 1;
        } else {
            x = x.wrapping_mul(3).wrapping_add(1);
        }
        steps += 1;
    }
    steps
}

pub fn ref_fnv1a_step(h: u64, x: u64) -> u64 {
    let mut hash = h;
    let mut v = x;
    let prime: u64 = 0x100000001b3;
    let mut i = 0;
    while i < 8 {
        let b = v & 0xff;
        hash ^= b;
        hash = hash.wrapping_mul(prime);
        v >>= 8;
        i += 1;
    }
    hash
}

pub fn ref_xorshift64_rounds(seed: u64, rounds: u64) -> u64 {
    let mut x = seed;
    let mut i = 0;
    while i < rounds {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        i += 1;
    }
    x
}

pub fn ref_is_prime(n: u64) -> u64 {
    if n < 2 {
        return 0;
    }
    if n == 2 {
        return 1;
    }
    if (n & 1) == 0 {
        return 0;
    }
    let mut d: u64 = 3;
    while d.wrapping_mul(d) <= n {
        if (n % d) == 0 {
            return 0;
        }
        d += 2;
    }
    1
}

pub fn ref_int_sqrt(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut lo: u64 = 1;
    let mut hi: u64 = n.min(0xffff_ffff);
    let mut ans: u64 = 0;
    while lo <= hi {
        let mid = lo + ((hi - lo) >> 1);
        if mid <= n / mid {
            ans = mid;
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    ans
}

/// Generate `num_funcs` distinct non-trivial Rust functions (~27 LOC each -> ~110K LOC for 4,096 funcs).
pub fn generate_bench_source(num_funcs: usize) -> (String, usize) {
    let mut s = String::with_capacity(num_funcs * 640);
    for i in 0..num_funcs {
        let k1 = 3 + ((i * 7) % 29) as u64;
        let k2 = 1 + ((i * 11) % 19) as u64;
        let sh1 = 1 + (i % 13) as u64;
        let sh2 = 1 + ((i / 3) % 11) as u64;
        let rounds = 4 + (i % 12) as u64;
        let mask = 0x5a5a_0000u64 | ((i as u64) & 0xffff);
        let c_fold = ((i % 17) as u64) + 5;
        let c_mul = ((i % 7) as u64) + 2;

        match i % 4 {
            0 => {
                // Hash-mix + branch loop
                s.push_str(&format!(
                    "pub fn bench_fn_{i}(a: u64, b: u64) -> u64 {{\n\
                     \x20   let mut h: u64 = a ^ {mask};\n\
                     \x20   let mut v: u64 = b + ({c_fold} * {c_mul});\n\
                     \x20   let mut acc: u64 = 0;\n\
                     \x20   let prime: u64 = 0x100000001b3;\n\
                     \x20   let mut k: u64 = 0;\n\
                     \x20   while k < {rounds} {{\n\
                     \x20       let byte: u64 = v & 0xff;\n\
                     \x20       h = h ^ byte;\n\
                     \x20       h = h * prime;\n\
                     \x20       if (h & 1) == 0 {{\n\
                     \x20           acc = acc + (h >> {sh1});\n\
                     \x20       }} else {{\n\
                     \x20           acc = acc ^ (h << {sh2});\n\
                     \x20       }}\n\
                     \x20       v = v >> 3;\n\
                     \x20       v = v + {k1};\n\
                     \x20       acc = acc ^ (v & 0x3f);\n\
                     \x20       k = k + 1;\n\
                     \x20   }}\n\
                     \x20   let mix: u64 = h ^ acc;\n\
                     \x20   let tag: u64 = mix >> {sh1};\n\
                     \x20   let out: u64 = (mix ^ tag) + {k2};\n\
                     \x20   return out;\n\
                     }}\n\n"
                ));
            }
            1 => {
                // Recurrence + Euclid-style mixing
                s.push_str(&format!(
                    "pub fn bench_fn_{i}(a: u64, b: u64) -> u64 {{\n\
                     \x20   let mut x: u64 = a + {k1};\n\
                     \x20   let mut y: u64 = b + {k2};\n\
                     \x20   let mut s0: u64 = 0;\n\
                     \x20   let mut s1: u64 = 1;\n\
                     \x20   let bias: u64 = {c_fold} + {c_mul};\n\
                     \x20   let mut k: u64 = 0;\n\
                     \x20   while k < {rounds} {{\n\
                     \x20       let t: u64 = s0 + s1 + bias;\n\
                     \x20       s0 = s1;\n\
                     \x20       s1 = t ^ (t >> {sh1});\n\
                     \x20       if x > y {{\n\
                     \x20           x = x - y;\n\
                     \x20       }} else {{\n\
                     \x20           y = y - x;\n\
                     \x20       }}\n\
                     \x20       x = x + (s1 & 0xff);\n\
                     \x20       y = y + (s0 & 0x3f) + 1;\n\
                     \x20       s0 = s0 ^ (x & 0x1f);\n\
                     \x20       k = k + 1;\n\
                     \x20   }}\n\
                     \x20   let sum: u64 = x + y;\n\
                     \x20   let fold: u64 = sum ^ (s0 << {sh2});\n\
                     \x20   let res: u64 = s1 ^ fold;\n\
                     \x20   return res;\n\
                     }}\n\n"
                ));
            }
            2 => {
                // Xorshift PRNG + Collatz branch step
                s.push_str(&format!(
                    "pub fn bench_fn_{i}(a: u64, b: u64) -> u64 {{\n\
                     \x20   let mut x: u64 = a ^ {mask};\n\
                     \x20   let mut y: u64 = b + ({c_fold} * 3);\n\
                     \x20   let mut cnt: u64 = 0;\n\
                     \x20   let mut k: u64 = 0;\n\
                     \x20   while k < {rounds} {{\n\
                     \x20       x = x ^ (x << 13);\n\
                     \x20       x = x ^ (x >> 7);\n\
                     \x20       x = x ^ (x << 17);\n\
                     \x20       if (y & 1) == 0 {{\n\
                     \x20           y = y >> 1;\n\
                     \x20           cnt = cnt + {k1};\n\
                     \x20       }} else {{\n\
                     \x20           y = y * 3 + 1;\n\
                     \x20           cnt = cnt + {k2};\n\
                     \x20       }}\n\
                     \x20       x = x + (y & 0x7f);\n\
                     \x20       cnt = cnt ^ (k + {c_mul});\n\
                     \x20       k = k + 1;\n\
                     \x20   }}\n\
                     \x20   let hi: u64 = y >> {sh2};\n\
                     \x20   let lo: u64 = x ^ cnt;\n\
                     \x20   let out: u64 = lo + hi;\n\
                     \x20   return out;\n\
                     }}\n\n"
                ));
            }
            _ => {
                // Div/mod checksum + ternary-like if/else-if/else
                s.push_str(&format!(
                    "pub fn bench_fn_{i}(a: u64, b: u64) -> u64 {{\n\
                     \x20   let mut acc: u64 = a + {mask};\n\
                     \x20   let mut modv: u64 = (b & 0xfff) + {k1} + 7;\n\
                     \x20   let step: u64 = {c_fold} ^ {c_mul};\n\
                     \x20   let mut k: u64 = 0;\n\
                     \x20   while k < {rounds} {{\n\
                     \x20       let r: u64 = acc % modv;\n\
                     \x20       if r < {k1} {{\n\
                     \x20           acc = acc + (r << {sh1}) + step;\n\
                     \x20       }} else if r < ({k1} + {k2}) {{\n\
                     \x20           acc = acc ^ (modv * {c_mul});\n\
                     \x20       }} else {{\n\
                     \x20           acc = acc + (acc >> {sh2});\n\
                     \x20       }}\n\
                     \x20       modv = modv + 3;\n\
                     \x20       acc = acc ^ (r + {k2});\n\
                     \x20       k = k + 1;\n\
                     \x20   }}\n\
                     \x20   let chk: u64 = acc ^ modv;\n\
                     \x20   let rot: u64 = chk >> {sh1};\n\
                     \x20   let out: u64 = chk + rot;\n\
                     \x20   return out;\n\
                     }}\n\n"
                ));
            }
        }
    }
    let lines = s.lines().count();
    (s, lines)
}

/// Evaluate generated `bench_fn_{i}(a, b)` in pure Rust for JIT verification.
pub fn ref_bench_fn(i: usize, a: u64, b: u64) -> u64 {
    let k1 = 3 + ((i * 7) % 29) as u64;
    let k2 = 1 + ((i * 11) % 19) as u64;
    let sh1 = 1 + (i % 13) as u64;
    let sh2 = 1 + ((i / 3) % 11) as u64;
    let rounds = 4 + (i % 12) as u64;
    let mask = 0x5a5a_0000u64 | ((i as u64) & 0xffff);
    let c_fold = ((i % 17) as u64) + 5;
    let c_mul = ((i % 7) as u64) + 2;

    match i % 4 {
        0 => {
            let mut h = a ^ mask;
            let mut v = b.wrapping_add(c_fold.wrapping_mul(c_mul));
            let mut acc = 0u64;
            let prime = 0x100000001b3u64;
            let mut k = 0u64;
            while k < rounds {
                let byte = v & 0xff;
                h ^= byte;
                h = h.wrapping_mul(prime);
                if (h & 1) == 0 {
                    acc = acc.wrapping_add(h >> sh1);
                } else {
                    acc ^= h << sh2;
                }
                v >>= 3;
                v = v.wrapping_add(k1);
                acc ^= v & 0x3f;
                k += 1;
            }
            let mix = h ^ acc;
            let tag = mix >> sh1;
            (mix ^ tag).wrapping_add(k2)
        }
        1 => {
            let mut x = a.wrapping_add(k1);
            let mut y = b.wrapping_add(k2);
            let mut s0 = 0u64;
            let mut s1 = 1u64;
            let bias = c_fold.wrapping_add(c_mul);
            let mut k = 0u64;
            while k < rounds {
                let t = s0.wrapping_add(s1).wrapping_add(bias);
                s0 = s1;
                s1 = t ^ (t >> sh1);
                if x > y {
                    x = x.wrapping_sub(y);
                } else {
                    y = y.wrapping_sub(x);
                }
                x = x.wrapping_add(s1 & 0xff);
                y = y.wrapping_add(s0 & 0x3f).wrapping_add(1);
                s0 ^= x & 0x1f;
                k += 1;
            }
            let sum = x.wrapping_add(y);
            let fold = sum ^ (s0 << sh2);
            s1 ^ fold
        }
        2 => {
            let mut x = a ^ mask;
            let mut y = b.wrapping_add(c_fold.wrapping_mul(3));
            let mut cnt = 0u64;
            let mut k = 0u64;
            while k < rounds {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                if (y & 1) == 0 {
                    y >>= 1;
                    cnt = cnt.wrapping_add(k1);
                } else {
                    y = y.wrapping_mul(3).wrapping_add(1);
                    cnt = cnt.wrapping_add(k2);
                }
                x = x.wrapping_add(y & 0x7f);
                cnt ^= k.wrapping_add(c_mul);
                k += 1;
            }
            let hi = y >> sh2;
            let lo = x ^ cnt;
            lo.wrapping_add(hi)
        }
        _ => {
            let mut acc = a.wrapping_add(mask);
            let mut modv = (b & 0xfff).wrapping_add(k1).wrapping_add(7);
            let step = c_fold ^ c_mul;
            let mut k = 0u64;
            while k < rounds {
                let r = acc % modv;
                if r < k1 {
                    acc = acc.wrapping_add(r << sh1).wrapping_add(step);
                } else if r < k1.wrapping_add(k2) {
                    acc ^= modv.wrapping_mul(c_mul);
                } else {
                    acc = acc.wrapping_add(acc >> sh2);
                }
                modv = modv.wrapping_add(3);
                acc ^= r.wrapping_add(k2);
                k += 1;
            }
            let chk = acc ^ modv;
            let rot = chk >> sh1;
            chk.wrapping_add(rot)
        }
    }
}
