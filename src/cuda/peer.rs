//! Directed peer load/store probe, deliberately without cuMemcpyPeer or
//! host staging. Only call on a dedicated worker with no current context.
use super::{Api, H, Result, null_mut};
use std::ptr::from_mut;

const PTX: &str = concat!(include_str!("peer.ptx"), "\0");
const GUARD: usize = 128;
const FRAME: usize = 65536 + 4 * GUARD;
const ALLOC: usize = FRAME + 4; // trailing device mismatch counter
const CANARY: u8 = 0x5a;
const SIZES: [usize; 7] = [4096, 1, 4095, 4096, 4097, 65536, 4096];
const PEER_UNSUPPORTED: i32 = 217;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    /// The initiator writes its local data into the owner's allocation.
    Push,
    /// The initiator reads the owner's data into its local allocation.
    Pull,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Verified { transfers: usize, bytes: usize },
    Unsupported(&'static str),
    NotRun(&'static str),
}

#[derive(Clone, Copy)]
struct Trial {
    from: usize,
    to: usize,
    bytes: usize,
    seed: u32,
}

impl Trial {
    fn new(round: usize, seed: u32) -> Result<Self> {
        let bytes = *SIZES.get(round).ok_or("bad peer trial")?;
        let t = Self {
            from: GUARD + round * 7,
            to: FRAME - bytes - GUARD - round * 9,
            bytes,
            seed: seed.wrapping_add((round as u32).wrapping_mul(0x9e37_79b9)),
        };
        if t.from + bytes > FRAME - GUARD || t.to + bytes > FRAME - GUARD {
            return Err("invalid peer transfer bounds".into());
        }
        Ok(t)
    }

    fn payload(self, i: usize) -> u8 {
        let x = self.seed.wrapping_add(i as u32);
        let x = (x ^ (x >> 16)).wrapping_mul(0x7feb_352d);
        let x = (x ^ (x >> 15)).wrapping_mul(0x846c_a68b);
        (x ^ (x >> 16)) as u8 | 128
    }

    fn expected(self, i: usize, source: bool) -> u8 {
        if i >= FRAME {
            0
        } else if source {
            self.payload(i)
        } else if (self.to..self.to + self.bytes).contains(&i) {
            self.payload(self.from + (i - self.to))
        } else {
            CANARY
        }
    }

    fn check(self, data: &[u8], source: bool) -> Result<()> {
        if data.len() != ALLOC {
            return Err("partial peer frame".into());
        }
        if let Some(i) = (0..ALLOC).find(|&i| data[i] != self.expected(i, source)) {
            return Err(format!(
                "peer verification source={source} offset={i} seed={:08x}",
                self.seed
            ));
        }
        Ok(())
    }
}

// Load only for this probe. Keep Api and the system library alive through
// teardown. Signatures and enum values match the 64-bit CUDA Driver ABI.
macro_rules! extensions {
    ($($name:ident($($ty:ty),*);)*) => {
        #[allow(non_snake_case)]
        struct Peer<'a> {
            api: &'a Api,
            $($name: unsafe extern "system" fn($($ty),*) -> i32,)*
        }
        impl<'a> Peer<'a> {
            fn load(api: &'a Api) -> Result<Self> {
                Ok(Self {
                    api,
                    $($name: unsafe { *api._lib.get(concat!(stringify!($name), "\0").as_bytes())
                        .map_err(|e| format!("{}: {e}", stringify!($name)))? },)*
                })
            }
            fn check(&self, name: &str, rc: i32) -> Result<()> { self.api.check(name, rc) }
        }
    }
}

extensions! {
    cuDeviceCanAccessPeer(*mut i32,i32,i32);
    cuDeviceGetAttribute(*mut i32,i32,i32);
    cuDeviceGetUuid(*mut [u8;16],i32);
    cuCtxEnablePeerAccess(H,u32);
    cuCtxDisablePeerAccess(H);
    cuCtxGetCurrent(*mut H);
    cuCtxSetCurrent(H);
    cuCtxSynchronize();
    cuPointerGetAttribute(H,i32,u64);
    cuMemsetD8_v2(u64,u8,usize);
    cuMemcpyDtoH_v2(H,u64,usize);
}

#[derive(Default, Clone, Copy)]
struct Endpoint {
    ctx: H,
    base: u64,
    ordinal: i32,
    frame: H,
    copy: H,
}

impl Endpoint {
    fn counter(self) -> u64 {
        self.base + FRAME as u64
    }

    fn init(&mut self, a: &Api, dev: i32, ordinal: i32) -> Result<()> {
        self.ordinal = ordinal;
        call!(a, cuCtxCreate_v2(&mut self.ctx, 0, dev))?;
        let mut module = null_mut();
        call!(a, cuModuleLoadData(&mut module, PTX.as_ptr().cast()))?;
        call!(
            a,
            cuModuleGetFunction(&mut self.copy, module, c"peer_copy".as_ptr())
        )?;
        call!(
            a,
            cuModuleGetFunction(&mut self.frame, module, c"frame".as_ptr())
        )?;
        call!(a, cuMemAlloc_v2(&mut self.base, ALLOC))?;
        let mut popped = null_mut();
        call!(a, cuCtxPopCurrent_v2(&mut popped))?;
        if popped != self.ctx || self.base == 0 || self.base.checked_add(ALLOC as u64).is_none() {
            return Err("invalid private CUDA endpoint".into());
        }
        Ok(())
    }

    // Must be called from the initiator after enabling access. Verify both
    // ends of the device range against the allocating context, not ordinals
    // alone. No managed or host-backed pointers are accepted.
    fn prove(self, p: &Peer) -> Result<()> {
        for ptr in [self.base, self.base + (ALLOC - 1) as u64] {
            let mut owner: H = null_mut();
            let mut kind = 0u32;
            let mut accessible = 0u64;
            let mut managed = 1u32;
            let mut ordinal = -1i32;
            call!(
                p,
                cuPointerGetAttribute(from_mut(&mut owner).cast(), 1, ptr)
            )?;
            call!(p, cuPointerGetAttribute(from_mut(&mut kind).cast(), 2, ptr))?;
            call!(
                p,
                cuPointerGetAttribute(from_mut(&mut accessible).cast(), 3, ptr)
            )?;
            call!(
                p,
                cuPointerGetAttribute(from_mut(&mut managed).cast(), 8, ptr)
            )?;
            call!(
                p,
                cuPointerGetAttribute(from_mut(&mut ordinal).cast(), 9, ptr)
            )?;
            if owner != self.ctx
                || ordinal != self.ordinal
                || kind != 2
                || managed != 0
                || accessible != ptr
            {
                return Err("CUDA device pointer ownership or peer VA mismatch".into());
            }
        }
        Ok(())
    }

    fn prepare(self, p: &Peer) -> Result<()> {
        call!(p, cuCtxSetCurrent(self.ctx))?;
        call!(p, cuMemsetD8_v2(self.base, CANARY, FRAME))?;
        call!(p, cuMemsetD8_v2(self.counter(), 0, 4))?;
        call!(p, cuCtxSynchronize())
    }

    fn pattern(self, p: &Peer, t: Trial, verify: bool) -> Result<()> {
        call!(p, cuCtxSetCurrent(self.ctx))?;
        let mut addr = self.base;
        let mut size = FRAME as u32;
        let mut seed = t.seed;
        let mut from = t.from as u32;
        let mut to = t.to as u32;
        let mut n = t.bytes as u32;
        let mut mode = u32::from(verify);
        let mut counter = self.counter();
        let mut args = [
            from_mut(&mut addr).cast(),
            from_mut(&mut size).cast(),
            from_mut(&mut seed).cast(),
            from_mut(&mut from).cast(),
            from_mut(&mut to).cast(),
            from_mut(&mut n).cast(),
            from_mut(&mut mode).cast(),
            from_mut(&mut counter).cast(),
        ];
        launch(p, self.frame, size, &mut args)
    }

    fn readback(self, p: &Peer, t: Trial, source: bool) -> Result<()> {
        let mut bytes = vec![0u8; ALLOC];
        call!(p, cuCtxSetCurrent(self.ctx))?;
        // Synchronous DtoH after both the copy and receiver verification.
        call!(
            p,
            cuMemcpyDtoH_v2(bytes.as_mut_ptr().cast(), self.base, ALLOC)
        )?;
        t.check(&bytes, source)
    }
}

fn launch(p: &Peer, kernel: H, n: u32, args: &mut [H]) -> Result<()> {
    call!(
        p.api,
        cuLaunchKernel(
            kernel,
            n.div_ceil(256),
            1,
            1,
            256,
            1,
            1,
            0,
            null_mut(),
            args.as_mut_ptr(),
            null_mut()
        )
    )?;
    call!(p, cuCtxSynchronize())
}

struct Session<'a> {
    p: Peer<'a>,
    initiator: Endpoint,
    owner: Endpoint,
    enabled: bool,
}

impl Session<'_> {
    fn mapped(&self) -> Result<()> {
        let p = &self.p;
        call!(p, cuCtxSetCurrent(self.initiator.ctx))?;
        self.initiator.prove(p)?;
        self.owner.prove(p)
    }

    fn transfer(&self, flow: Flow, round: usize, t: Trial) -> Result<()> {
        let p = &self.p;
        let (src, dst) = match flow {
            Flow::Push => (self.initiator, self.owner),
            Flow::Pull => (self.owner, self.initiator),
        };
        src.prepare(p)?;
        dst.prepare(p)?;
        src.pattern(p, t, false)?;
        if round == 0 {
            // Negative control: before copying, all bytes in the destination
            // payload must differ. Read just the mismatch count here.
            dst.pattern(p, t, true)?;
            let mut errors = 0u32;
            call!(
                p,
                cuMemcpyDtoH_v2(from_mut(&mut errors).cast(), dst.counter(), 4)
            )?;
            if errors != t.bytes as u32 {
                return Err("receiver negative control failed".into());
            }
            dst.prepare(p)?;
        }
        call!(p, cuCtxSetCurrent(self.initiator.ctx))?;
        let mut from = src.base + t.from as u64;
        let mut to = dst.base + t.to as u64;
        let mut n = t.bytes as u32;
        let mut args = [
            from_mut(&mut from).cast(),
            from_mut(&mut to).cast(),
            from_mut(&mut n).cast(),
        ];
        launch(p, self.initiator.copy, n, &mut args)?;
        dst.pattern(p, t, true)?;
        dst.readback(p, t, false)?;
        src.readback(p, t, true)
    }

    fn close(&mut self) -> Result<()> {
        let p = &self.p;
        let mut result = Ok(());
        if self.enabled {
            result = call!(p, cuCtxSetCurrent(self.initiator.ctx))
                .and_then(|_| call!(p, cuCtxDisablePeerAccess(self.owner.ctx)));
            self.enabled = false;
        }
        // Destroying each private context releases its module and buffers.
        // The initiator goes first, so it can no longer refer to the owner.
        for endpoint in [&mut self.initiator, &mut self.owner] {
            if !endpoint.ctx.is_null() {
                let ctx = std::mem::replace(&mut endpoint.ctx, null_mut());
                result = result.and(call!(p.api, cuCtxDestroy_v2(ctx)));
            }
        }
        result
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

// A group is not proof of the translation mode or a passthrough VM.
// This diagnostic conservatively skips that Linux configuration.
#[cfg(target_os = "linux")]
fn linux_group(pci: &str) -> Result<bool> {
    match std::fs::symlink_metadata(format!("/sys/bus/pci/devices/{pci}/iommu_group")) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("cannot inspect IOMMU group: {e}")),
    }
}

/// Probe one ordered access between two entries of the application's
/// explicitly pinned pool. An unavailable capability never starts a copy.
/// Verified means that the CUDA peer mapping was exercised by instructions
/// on the initiator. It does not identify the physical bus or transport.
pub fn exercise(pool: &[String], initiator: usize, owner: usize, flow: Flow) -> Result<Outcome> {
    crate::scheduler::validate_pool_binding(pool)?;
    if initiator == owner || initiator >= pool.len() || owner >= pool.len() {
        return Err("invalid peer endpoints".into());
    }
    let requested = [
        crate::identity::canonical_pci(&pool[initiator])?,
        crate::identity::canonical_pci(&pool[owner])?,
    ];
    let a = Api::load()?;
    let p = Peer::load(&a)?;
    let mut current = null_mut();
    call!(p, cuCtxGetCurrent(&mut current))?;
    if !current.is_null() {
        return Err("peer probe requires an isolated thread".into());
    }
    let mut n = 0;
    call!(a, cuDeviceGetCount(&mut n))?;
    let mut found = [None; 2];
    for index in 0..n {
        let (dev, addr, _) = a.device(index as usize)?;
        let addr = crate::identity::canonical_pci(&addr)?;
        if let Some(slot) = requested.iter().position(|x| x == &addr)
            && found[slot].replace((dev, index)).is_some()
        {
            return Err(format!("ambiguous CUDA PCI address {addr}"));
        }
    }
    let [Some((local, i)), Some((peer, j))] = found else {
        return Ok(Outcome::NotRun("CUDA_ENDPOINT_NOT_VISIBLE"));
    };
    let mut can = -1;
    call!(p, cuDeviceCanAccessPeer(&mut can, local, peer))?;
    match can {
        0 => return Ok(Outcome::Unsupported("CAN_ACCESS_PEER_FALSE")),
        1 => (),
        _ => return Err("invalid CUDA peer query result".into()),
    }
    let mut ids = [[0u8; 16]; 2];
    for (k, dev) in [local, peer].into_iter().enumerate() {
        a.verify(dev, &requested[k])?;
        #[cfg(target_os = "linux")]
        if linux_group(&requested[k])? {
            return Ok(Outcome::NotRun("LINUX_IOMMU_GROUP_PRESENT"));
        }
        let mut unified = 0;
        call!(p, cuDeviceGetAttribute(&mut unified, 41, dev))?;
        if unified != 1 {
            return Ok(Outcome::NotRun("UVA_REQUIRED"));
        }
        call!(p, cuDeviceGetUuid(&mut ids[k], dev))?;
    }
    if ids[0] == ids[1] || ids.contains(&[0; 16]) {
        return Err("invalid or duplicate CUDA UUID".into());
    }
    let mut session = Session {
        p,
        initiator: Endpoint::default(),
        owner: Endpoint::default(),
        enabled: false,
    };
    session.initiator.init(&a, local, i)?;
    session.owner.init(&a, peer, j)?;
    let p = &session.p;
    call!(p, cuCtxSetCurrent(session.initiator.ctx))?;
    // SAFETY: two distinct, live, private contexts. Flags are reserved.
    let rc = unsafe { (p.cuCtxEnablePeerAccess)(session.owner.ctx, 0) };
    if rc == PEER_UNSUPPORTED {
        session.close()?;
        return Ok(Outcome::Unsupported("ENABLE_UNSUPPORTED"));
    }
    p.check("cuCtxEnablePeerAccess", rc)?;
    session.enabled = true;
    session.mapped()?;
    let seed = 0x5200_0000
        ^ (i as u32).rotate_left(9)
        ^ (j as u32)
        ^ if flow == Flow::Pull { 0x9ab0_0000 } else { 0 };
    for round in 0..SIZES.len() {
        let t = Trial::new(round, seed)?;
        session
            .transfer(flow, round, t)
            .map_err(|e| format!("trial={} bytes={} {e}", round + 1, t.bytes))?;
    }
    session.mapped()?;
    session.close()?;
    Ok(Outcome::Verified {
        transfers: SIZES.len(),
        bytes: SIZES.iter().sum(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_page_guards_and_boundaries() {
        assert_eq!(SIZES[0], 4096);
        assert!(Trial::new(SIZES.len(), 0).is_err());
        for round in 0..SIZES.len() {
            let t = Trial::new(round, 0x8367).unwrap();
            let mut src: Vec<_> = (0..ALLOC).map(|i| t.expected(i, true)).collect();
            let mut dst = vec![CANARY; ALLOC];
            dst[FRAME..].fill(0);
            assert!(t.check(&dst, false).is_err());
            dst[t.to..t.to + t.bytes].copy_from_slice(&src[t.from..t.from + t.bytes]);
            t.check(&dst, false).unwrap();
            for i in [
                0,
                t.to - 1,
                t.to,
                t.to + t.bytes - 1,
                t.to + t.bytes,
                FRAME - 1,
                FRAME,
            ] {
                dst[i] ^= 1;
                assert!(t.check(&dst, false).is_err());
                dst[i] ^= 1;
            }
            src[t.from] ^= 1;
            assert!(t.check(&src, true).is_err());
            assert!(t.check(&dst[1..], false).is_err());
        }
    }
}
