// SPDX-License-Identifier: GPL-2.0-only
//! Pre-boot R535 requests are asynchronous. No other producer or firmware
//! can own the queue until both messages and the platform snapshot agree.
use super::{
    BAD, CMD, MSG, PAGE, READ, Result, SIZE, Session, WRITE, packet, registry, startup::Loader,
    system,
};
use registry::{Entry, Value};

pub(super) const SYSTEM: u32 = 72;
pub(super) const REGISTRY: u32 = 73;
pub(super) const OPTIONS: [Entry<'static>; 2] = [
    Entry {
        key: "RMSecBusResetEnable",
        value: Value::Dword(1),
    },
    Entry {
        key: "RMForcePcieConfigSave",
        value: Value::Dword(1),
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Platform {
    pub system: system::System,
    pub fb: u64,
    pub first_reserved: u64,
}

impl Session {
    fn empty_cmd(&mut self, io: &impl Loader) -> Result<()> {
        self.check_owner(io)?;
        self.host.check(io)?;
        if self.host.head != 0
            || self.host.tail != 0
            || self.host.tx_seq != 0
            || io.load(MSG + WRITE) != 0
            || io.load(MSG + READ) != 0
            || !super::startup::geometry(io, CMD)
        {
            return Err(BAD);
        }
        Ok(())
    }

    pub(super) fn preload(&mut self, io: &mut impl Loader, scratch: &mut [u8]) -> Result<()> {
        self.empty_cmd(io)?;
        let platform = io.platform()?;
        let (first, rest) = scratch.split_first_chunk_mut::<PAGE>().ok_or(SIZE)?;
        let (second, data) = rest.split_first_chunk_mut::<PAGE>().ok_or(SIZE)?;
        let sys = data.get_mut(..system::BYTES).ok_or(SIZE)?;
        if platform.first_reserved == 0
            || platform.first_reserved >= platform.fb
            || !(platform.fb | platform.first_reserved).is_multiple_of(PAGE as u64)
            || !system::encode(sys, platform.system)
        {
            return Err(-22);
        }
        if packet::encode(first, SYSTEM, 0, sys) != Some(PAGE) {
            return Err(SIZE);
        }
        let n = registry::encode(data, &OPTIONS).ok_or(SIZE)?;
        if packet::encode(second, REGISTRY, 1, data.get(..n).ok_or(SIZE)?) != Some(PAGE) {
            return Err(SIZE);
        }
        io.page(CMD + PAGE, first, true)?;
        io.page(CMD + 2 * PAGE, second, true)?;
        if io.platform()? != platform {
            return Err(-116);
        }
        self.empty_cmd(io)?;
        self.platform = Some(platform);
        self.host.head = 2;
        self.host.tx_seq = 2;
        // A single release store makes the complete prefix visible.
        io.publish(CMD + WRITE, 2);
        Ok(())
    }
}
