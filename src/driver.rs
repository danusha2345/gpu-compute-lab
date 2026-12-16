//! Select by physical address, never by the relative order of two API lists.
//! Portable selection favors OpenCL. Experiments with native DRM require
//! explicit opt-in and aren't used to retry a failed GPU submission.
use crate::{ComputeQueue, cuda, identity, opencl, transfer};
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    OpenCl,
    Cuda,
    Vulkan,
}

/// A trusted workload. OpenCL C is shared across vendors. A CUDA equivalent
/// is optional and used only for the CUDA backend. Both export `step`.
#[derive(Clone, Copy)]
pub struct Program<'a> {
    pub opencl: &'a str,
    pub ptx: Option<&'a std::ffi::CStr>,
}

impl Backend {
    pub fn name(self) -> &'static str {
        match self {
            Self::OpenCl => "opencl",
            Self::Cuda => "cuda",
            Self::Vulkan => "vulkan",
        }
    }
}

/// Immutable PCI pin with a hint for enumeration. Each queue validates the
/// address again before creating its context, including after device reorder.
#[derive(Debug)]
pub struct Adapter {
    pci: String,
    backend: Backend,
    index: usize,
}

fn choose(
    pci: &str,
    preferred: Option<Backend>,
    mut enumerate: impl FnMut(Backend) -> Result<Vec<Option<String>>>,
) -> Result<Adapter> {
    let mut reasons = Vec::new();
    for backend in [Backend::OpenCl, Backend::Cuda, Backend::Vulkan] {
        if preferred.is_some_and(|want| want != backend) {
            continue;
        }
        let entries = match enumerate(backend) {
            Ok(v) => v,
            Err(e) => {
                reasons.push(format!("{} unavailable ({e})", backend.name()));
                continue;
            }
        };
        let mut selected = entries
            .iter()
            .enumerate()
            .filter(|(_, addr)| identity::check_pin(pci, addr.as_deref()).is_ok());
        if let Some((index, _)) = selected.next() {
            if selected.next().is_some() {
                return Err(format!("ambiguous {} PCI address {pci}", backend.name()));
            }
            return Ok(Adapter {
                pci: pci.to_owned(),
                backend,
                index,
            });
        }
        reasons.push(format!("{} has no verified match", backend.name()));
    }
    Err(format!("GPU {pci}: {}", reasons.join(", ")))
}

impl Adapter {
    /// None enables automatic selection during enumeration only.
    pub fn select(pci: &str, preferred: Option<Backend>) -> Result<Self> {
        let pci = identity::canonical_pci(pci)?;
        identity::require_pci(Some(&pci))?;
        choose(&pci, preferred, |backend| match backend {
            Backend::OpenCl => opencl::addresses(),
            Backend::Cuda => cuda::addresses(),
            Backend::Vulkan => crate::vulkan::addresses(),
        })
    }
    pub fn pci(&self) -> &str {
        &self.pci
    }
    pub fn backend(&self) -> Backend {
        self.backend
    }
    /// Direct access to Vulkan's persistent table and workgroup selection.
    pub fn vulkan_queue(&self, words: usize) -> Result<crate::vulkan::Queue> {
        if self.backend != Backend::Vulkan {
            return Err("select the Vulkan backend first".into());
        }
        crate::vulkan::Queue::pinned(self.index, self.pci(), words)
    }
    /// Compile a trusted application shader with three storage buffers.
    ///
    /// # Safety
    /// Supply valid Vulkan 1.1 compute SPIR-V for the selected device, entry
    /// main, specialization ID 0 = local_size_x (32/64/128/256), y=z=1.
    /// The u32 push constant at offset zero is the word count. In set 0,
    /// bindings 0/1/2 are respectively readonly input, writeonly output and
    /// readonly table[256], all std430 arrays of u32. A work item i must
    /// return before access for i>=count, otherwise read only input[i] and
    /// valid table indices and write exactly output[i]. Must terminate, race
    /// free, without other resources or optional device features.
    pub unsafe fn vulkan_with_spirv(
        &self,
        words: usize,
        spirv: &[u8],
    ) -> Result<crate::vulkan::Queue> {
        if self.backend != Backend::Vulkan {
            return Err("select the Vulkan backend first".into());
        }
        // SAFETY: identical contract forwarded from the application.
        unsafe { crate::vulkan::Queue::custom(self.index, self.pci(), words, spirv) }
    }
    pub fn queue(&self, words: usize) -> Result<Box<dyn ComputeQueue>> {
        let pin = Some(self.pci());
        match self.backend {
            Backend::OpenCl => Ok(Box::new(opencl::Queue::pinned(self.index, words, pin)?)),
            Backend::Vulkan => Ok(Box::new(self.vulkan_queue(words)?)),
            Backend::Cuda => Ok(Box::new(cuda::Queue::pinned(
                self.index,
                words,
                cuda::Mode::Direct,
                pin,
            )?)),
        }
    }
    /// Compile once and reuse the same queue and device allocation.
    ///
    /// # Safety
    /// Supply trusted, terminating, race-free kernels. OpenCL must export
    /// `__kernel void step(__global uint *data)`, with one work item per word.
    /// CUDA must export `step(u64 data, u32 n)` and guard the tail of the
    /// 256-thread grid. Each work item may only read/write its own word.
    pub unsafe fn queue_with_program(
        &self,
        words: usize,
        program: Program<'_>,
    ) -> Result<Box<dyn ComputeQueue>> {
        let pin = Some(self.pci());
        // SAFETY: the caller guarantees the selected ABI and memory contract.
        unsafe {
            match self.backend {
                Backend::Vulkan => Err("Vulkan programs require vulkan_with_spirv".into()),
                Backend::OpenCl => Ok(Box::new(opencl::Queue::load_source(
                    self.index,
                    words,
                    pin,
                    program.opencl,
                )?)),
                Backend::Cuda => {
                    let ptx = program.ptx.ok_or("CUDA backend requires a PTX kernel")?;
                    Ok(Box::new(cuda::Queue::load_ptx(
                        self.index,
                        words,
                        cuda::Mode::Direct,
                        ptx,
                        pin,
                    )?))
                }
            }
        }
    }

    /// Full guard and payload verification. The chosen path is never silently
    /// replaced after submission, including after a partial completion.
    pub fn check_copies(&self) -> Result<()> {
        match self.backend {
            Backend::OpenCl => opencl::copy::execute(self.index, self.pci()),
            Backend::Vulkan => crate::vulkan::check_copies(self.index, self.pci()),
            Backend::Cuda => cuda::vmm::pinned_crossing(self.index, Some(self.pci())).map(|_| ()),
        }
    }
    /// Small deterministic test, including reuse of one compute queue.
    pub fn smoke(&self) -> Result<String> {
        self.check_copies()?;
        let mut queue = self.queue(4097)?;
        let mut verified = 0;
        for steps in [1, 7, 33] {
            let mut data = crate::input(4097, 0x5918 ^ steps);
            let mut expected = data.clone();
            crate::reference(&mut expected, steps);
            queue.execute(&mut data, steps)?;
            crate::validate(&data, &expected)?;
            verified += data.len();
        }
        Ok(format!(
            "pci={} backend={} index={} copies={} payload_bytes={} checked_bytes={} compute_runs=3 compute_words={verified}",
            self.pci,
            self.backend.name(),
            self.index,
            transfer::WAVES * transfer::plan::BATCH,
            transfer::plan::PAYLOAD_BYTES,
            transfer::WAVES * transfer::FRAME
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PCI: &str = "0000:ab:02.1";
    #[test]
    fn missing_kernel_is_rejected_before_opening_a_device() {
        for backend in [Backend::OpenCl, Backend::Cuda] {
            let a = choose(PCI, Some(backend), |_| Ok(vec![Some(PCI.into())])).unwrap();
            for opencl in ["", "   ", "x\0y"] {
                // SAFETY: malformed input is rejected before compilation.
                let result = unsafe { a.queue_with_program(1, Program { opencl, ptx: None }) };
                assert!(
                    matches!(result,Err(ref e) if e.contains("OpenCL source") || e.contains("PTX kernel"))
                );
            }
        }
    }
    #[test]
    fn auto_uses_portable_provider_without_loading_cuda() {
        let a = choose(PCI, None, |api| {
            assert_eq!(api, Backend::OpenCl);
            Ok(vec![
                None,
                Some("0000:01:00.0".into()),
                Some("00000000:AB:02.1".into()),
            ])
        })
        .unwrap();
        assert_eq!((a.backend(), a.index), (Backend::OpenCl, 2));
    }
    #[test]
    fn different_ordinals_and_absent_icds_are_supported() {
        for missing in [true, false] {
            let a = choose(PCI, None, |api| match api {
                Backend::OpenCl if missing => Err("no ICD".into()),
                Backend::OpenCl => Ok(vec![None, Some("0000:ab:02.0".into())]),
                Backend::Cuda => Ok(vec![Some(PCI.into())]),
                Backend::Vulkan => panic!("CUDA was already selected"),
            })
            .unwrap();
            assert_eq!((a.backend(), a.index), (Backend::Cuda, 0));
        }
    }
    #[test]
    fn vulkan_fallback_only_during_selection() {
        let a = choose(PCI, None, |api| match api {
            Backend::Vulkan => Ok(vec![Some(PCI.to_owned())]),
            _ => Err("missing runtime".into()),
        })
        .unwrap();
        assert_eq!(a.backend(), Backend::Vulkan);
        // SAFETY: no shader is loaded for this unsupported combination.
        assert!(
            unsafe {
                a.queue_with_program(
                    32,
                    Program {
                        opencl: "",
                        ptx: None,
                    },
                )
            }
            .is_err()
        );
    }
    #[test]
    fn rejects_ambiguous_unidentified_and_wrong_provider() {
        assert!(choose(PCI, None, |_| Ok(vec![Some(PCI.into()); 2])).is_err());
        assert!(choose(PCI, None, |_| Ok(vec![None])).is_err());
        assert!(
            choose(PCI, Some(Backend::Cuda), |api| {
                assert_eq!(api, Backend::Cuda);
                Err("not supported".into())
            })
            .is_err()
        );
    }
}
