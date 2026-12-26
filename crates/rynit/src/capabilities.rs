//! Linux service capability policies for the post-fork launch path.

use rustix::io::{Errno, Result};
use rustix::thread::{self, CapabilitySet};
use std::io;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CapabilityPolicy {
    pub bounding: Option<CapabilitySet>,
    pub ambient: Option<CapabilitySet>,
}

impl CapabilityPolicy {
    pub fn configured(self) -> bool {
        self != Self::default()
    }

    pub(crate) fn validate(self) -> io::Result<()> {
        if let Some(ambient) = self.ambient
            && !ambient.is_empty()
            && !self.bounding.is_some_and(|bound| bound.contains(ambient))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "ambient capabilities must be listed in CapabilityBoundingSet",
            ));
        }
        Ok(())
    }

    pub(crate) fn prepare(self, uid: Option<u32>) -> Result<bool> {
        thread::clear_ambient_capability_set()?;
        let ambient = self.ambient.unwrap_or_else(CapabilitySet::empty);
        if let Some(allowed) = self.bounding {
            limit_bounding(allowed, ambient)?;
        }
        let keep = uid.is_some_and(|uid| uid != 0) && !ambient.is_empty();
        if keep {
            thread::set_keep_capabilities(true)?;
        }
        Ok(keep)
    }

    pub(crate) fn finish(self, kept_across_uid_change: bool) -> Result<()> {
        if kept_across_uid_change {
            thread::set_keep_capabilities(false)?;
        }
        let ambient = self.ambient.unwrap_or_else(CapabilitySet::empty);
        let mut caps = thread::capabilities(None)?;
        if !caps.permitted.contains(ambient) {
            return Err(Errno::PERM);
        }
        if kept_across_uid_change {
            caps.permitted = ambient;
            caps.effective = ambient;
        } else if let Some(allowed) = self.bounding {
            caps.permitted &= allowed;
            caps.effective &= allowed;
        }
        // Bounding alone does not restrict capabilities already in the
        // inheritable set. Replace that set before exec.
        caps.inheritable = ambient;
        thread::set_capabilities(None, caps)?;
        for cap in ambient.iter() {
            thread::configure_capability_in_ambient_set(cap, true)?;
        }
        Ok(())
    }
}

fn limit_bounding(allowed: CapabilitySet, ambient: CapabilitySet) -> Result<()> {
    // Linux capability ABI v3 represents 64 bits. The kernel reports EINVAL
    // beyond its contiguous range of supported capability numbers.
    for index in 0..u64::BITS {
        let cap = CapabilitySet::from_bits_retain(1 << index);
        match thread::capability_is_in_bounding_set(cap) {
            Ok(true) if !allowed.contains(cap) => thread::remove_capability_from_bounding_set(cap)?,
            // Even inherited permitted or inheritable bits cannot be used
            // to grant a capability outside the manager's inherited bound.
            Ok(false) if ambient.contains(cap) => return Err(Errno::PERM),
            Ok(_) => {}
            Err(Errno::INVAL) if index != 0 && allowed.bits() >> index == 0 => break,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub(crate) fn parse(value: &str) -> io::Result<CapabilitySet> {
    value
        .split_ascii_whitespace()
        .try_fold(CapabilitySet::empty(), |set, name| {
            let cap = name
                .strip_prefix("CAP_")
                .and_then(CapabilitySet::from_name)
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("unknown Linux capability {name}"),
                    )
                })?;
            Ok(set | cap)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Unit;
    use std::path::PathBuf;

    #[test]
    fn capabilities_accept_an_empty_bound_and_require_ambient_subset() {
        let parse_unit = |directives| {
            Unit::parse(
                "privileged.service",
                &format!("[Service]\nExecStart=/bin/true\n{directives}"),
                PathBuf::new(),
            )
        };
        assert_eq!(
            parse_unit("CapabilityBoundingSet=")
                .unwrap()
                .capabilities
                .bounding,
            Some(CapabilitySet::empty()),
        );
        assert_eq!(
            parse_unit(
                "CapabilityBoundingSet=CAP_CHOWN CAP_NET_ADMIN\nAmbientCapabilities=CAP_CHOWN"
            )
            .unwrap()
            .capabilities
            .ambient,
            Some(CapabilitySet::CHOWN),
        );
        assert!(
            parse_unit("CapabilityBoundingSet=CAP_CHOWN\nAmbientCapabilities=CAP_NET_ADMIN")
                .is_err()
        );
        assert!(parse_unit("AmbientCapabilities=CAP_CHOWN").is_err());
        assert!(parse_unit("CapabilityBoundingSet=CAP_UNKNOWN").is_err());
    }
}
