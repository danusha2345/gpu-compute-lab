//! Placement for the explicit compatibility library. The native API keeps
//! device-local storage by default for data reused across many dispatches.
use crate::Transport;
use std::sync::OnceLock;

pub(super) struct Storage {
    pub id: u64,
    pub shared: bool,
}

// Measured for host-visible buffers through 1 MiB. Keep larger working
// sets local unless the caller explicitly selects shared placement.
const SHARED_LIMIT: usize = 1 << 20;
#[derive(Debug, PartialEq, Eq, Copy, Clone)]
enum Mode {
    Auto,
    Staged,
    Shared,
}

fn mode(value: Option<&str>) -> Result<Mode, String> {
    match value {
        None | Some("auto") => Ok(Mode::Auto),
        Some("staged") => Ok(Mode::Staged),
        Some("shared") => Ok(Mode::Shared),
        _ => Err("expected GCL_MEMORY_MODE=auto, staged or shared".into()),
    }
}

fn choose<T>(
    provider: &mut T,
    policy: Mode,
    bytes: usize,
    shared: impl FnOnce(&mut T, usize) -> Result<u64, String>,
    staged: impl FnOnce(&mut T, usize) -> Result<u64, String>,
) -> Result<Storage, String> {
    if policy == Mode::Shared || (policy == Mode::Auto && bytes <= SHARED_LIMIT) {
        match shared(provider, bytes) {
            Ok(id) => return Ok(Storage { id, shared: true }),
            Err(e) if policy == Mode::Shared => return Err(e),
            // No queue work is issued by alloc_shared. alloc rechecks arena
            // health, including after a failed host allocation.
            Err(_) => {}
        }
    }
    staged(provider, bytes).map(|id| Storage { id, shared: false })
}

pub(super) fn allocate(arena: &mut Transport, bytes: usize) -> Result<Storage, String> {
    static POLICY: OnceLock<Result<Mode, String>> = OnceLock::new();
    let policy = POLICY
        .get_or_init(|| match std::env::var("GCL_MEMORY_MODE") {
            Ok(v) => mode(Some(&v)),
            Err(std::env::VarError::NotPresent) => mode(None),
            Err(_) => Err("invalid GCL_MEMORY_MODE".into()),
        })
        .clone()?;
    let policy = if policy == Mode::Auto && arena.route() == crate::Route::Cpu {
        Mode::Staged
    } else {
        policy
    };
    choose(
        arena,
        policy,
        bytes,
        Transport::alloc_shared,
        Transport::alloc,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn policy_has_an_explicit_fallback_and_size_boundary() {
        assert_eq!(mode(None), Ok(Mode::Auto));
        assert_eq!(mode(Some("auto")), Ok(Mode::Auto));
        assert_eq!(mode(Some("shared")), Ok(Mode::Shared));
        assert_eq!(mode(Some("staged")), Ok(Mode::Staged));
        assert!(mode(Some("other")).is_err());
        let route = |p, n, available: bool| {
            let mut calls = Vec::new();
            let storage = choose(
                &mut calls,
                p,
                n,
                |x, _| {
                    x.push("shared");
                    available.then_some(7).ok_or_else(|| "unsupported".into())
                },
                |x, _| {
                    x.push("staged");
                    Ok(8)
                },
            );
            (storage.map(|s| (s.id, s.shared)), calls)
        };
        assert_eq!(
            route(Mode::Auto, SHARED_LIMIT, true),
            (Ok((7, true)), vec!["shared"])
        );
        assert_eq!(
            route(Mode::Auto, SHARED_LIMIT + 4, true),
            (Ok((8, false)), vec!["staged"])
        );
        assert_eq!(
            route(Mode::Auto, 4, false),
            (Ok((8, false)), vec!["shared", "staged"])
        );
        assert_eq!(
            route(Mode::Staged, 4, true),
            (Ok((8, false)), vec!["staged"])
        );
        assert_eq!(
            route(Mode::Shared, 4, false),
            (Err("unsupported".into()), vec!["shared"])
        );
    }
}
