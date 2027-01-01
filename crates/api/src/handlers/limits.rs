// SPDX-License-Identifier: Apache-2.0

//! Resource limits and counts as `DomainJoinDaoImpl.setResourceLimits` and
//! `AccountJoinDaoImpl.setResourceLimits` show them: shared by `listDomains` and
//! `listAccounts`, whose view rows and responses name the fields alike.

use stapelwolk_accounting::{BYTES_PER_GIB, ResourceType, UNLIMITED};

use crate::response::java_double;

/// One resource type as shown: the limit, the count and what is left.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Shown {
    pub limit: String,
    pub total: i64,
    pub available: String,
}

/// All resource types as shown, in [`ResourceType::ALL`] order. Secondary storage's count
/// is a `float` in GiB, kept apart.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Display {
    pub types: Vec<Shown>,
    pub secondary_storage_total: f32,
}

const UNLIMITED_TEXT: &str = "Unlimited";

/// `limits` and `totals` in [`ResourceType::ALL`] order. `full_view` shows every limit as
/// unlimited. `ip_free`, for accounts, caps the public IPs available at the free addresses.
pub(crate) fn display(
    limits: &[i64; 17],
    totals: &[Option<i64>; 17],
    full_view: bool,
    ip_free: Option<i64>,
) -> Display {
    let gib = BYTES_PER_GIB;
    let mut types = Vec::with_capacity(17);
    let mut secondary_storage_total = 0.0;
    for (i, ty) in ResourceType::ALL.iter().enumerate() {
        let (limit, total) = (limits[i], totals[i]);
        let unlimited = full_view || limit == UNLIMITED;
        let text = |v: i64| {
            if unlimited {
                UNLIMITED_TEXT.to_string()
            } else {
                v.to_string()
            }
        };
        types.push(match ty {
            ResourceType::SecondaryStorage => {
                // A float count; a double left.
                let total = total.unwrap_or(0) as f32 / gib as f32;
                secondary_storage_total = total;
                Shown {
                    limit: text(limit / gib),
                    total: 0,
                    available: if unlimited {
                        UNLIMITED_TEXT.to_string()
                    } else {
                        java_double(limit as f64 / gib as f64 - f64::from(total))
                    },
                }
            }
            ResourceType::PublicIp if ip_free.is_some() => {
                let total = total.unwrap_or(0);
                let mut ips = limit.wrapping_sub(total);
                let mut capped = false;
                if let Some(free) = ip_free
                    && ips > free
                {
                    ips = free;
                    capped = true;
                }
                Shown {
                    limit: text(limit),
                    total,
                    available: if unlimited && !capped {
                        UNLIMITED_TEXT.to_string()
                    } else {
                        ips.to_string()
                    },
                }
            }
            ty if ty.is_storage() => {
                let (limit, total) = (limit / gib, total.unwrap_or(0) / gib);
                Shown {
                    limit: text(limit),
                    total,
                    available: text(limit.wrapping_sub(total)),
                }
            }
            _ => {
                let total = total.unwrap_or(0);
                Shown {
                    limit: text(limit),
                    total,
                    available: text(limit.wrapping_sub(total)),
                }
            }
        });
    }
    Display {
        types,
        secondary_storage_total,
    }
}

/// The own limits and the counts of a `domain_view` or `account_view` row, in
/// [`ResourceType::ALL`] order.
macro_rules! row_limits {
    ($row:expr) => {{
        let r = $row;
        (
            [
                r.vm_limit,
                r.ip_limit,
                r.volume_limit,
                r.snapshot_limit,
                r.template_limit,
                r.project_limit,
                r.network_limit,
                r.vpc_limit,
                r.cpu_limit,
                r.memory_limit,
                r.primary_storage_limit,
                r.secondary_storage_limit,
                r.backup_limit,
                r.backup_storage_limit,
                r.bucket_limit,
                r.object_storage_limit,
                r.gpu_limit,
            ],
            [
                r.vm_total,
                r.ip_total,
                r.volume_total,
                r.snapshot_total,
                r.template_total,
                r.project_total,
                r.network_total,
                r.vpc_total,
                r.cpu_total,
                r.memory_total,
                r.primary_storage_total,
                r.secondary_storage_total,
                r.backup_total,
                r.backup_storage_total,
                r.bucket_total,
                r.object_storage_total,
                r.gpu_total,
            ],
        )
    }};
}
pub(crate) use row_limits;

/// Sets the limit fields of a `DomainResponse` or `AccountResponse` from a [`Display`].
macro_rules! set_limits {
    ($response:expr, $display:expr) => {{
        let r = &mut $response;
        let d = $display;
        let mut t = d
            .types
            .into_iter()
            .map(|s| (Some(s.limit), Some(s.total), Some(s.available)));
        let mut next = || t.next().unwrap_or_default();
        (r.vm_limit, r.vm_total, r.vm_available) = next();
        (r.ip_limit, r.ip_total, r.ip_available) = next();
        (r.volume_limit, r.volume_total, r.volume_available) = next();
        (r.snapshot_limit, r.snapshot_total, r.snapshot_available) = next();
        (r.template_limit, r.template_total, r.template_available) = next();
        (r.project_limit, r.project_total, r.project_available) = next();
        (r.network_limit, r.network_total, r.network_available) = next();
        (r.vpc_limit, r.vpc_total, r.vpc_available) = next();
        (r.cpu_limit, r.cpu_total, r.cpu_available) = next();
        (r.memory_limit, r.memory_total, r.memory_available) = next();
        (
            r.primary_storage_limit,
            r.primary_storage_total,
            r.primary_storage_available,
        ) = next();
        let (limit, _, available) = next();
        (r.secondary_storage_limit, r.secondary_storage_available) = (limit, available);
        r.secondary_storage_total = d.secondary_storage_total;
        (r.backup_limit, r.backup_total, r.backup_available) = next();
        (
            r.backup_storage_limit,
            r.backup_storage_total,
            r.backup_storage_available,
        ) = next();
        (r.bucket_limit, r.bucket_total, r.bucket_available) = next();
        (
            r.object_storage_limit,
            r.object_storage_total,
            r.object_storage_available,
        ) = next();
        (r.gpu_limit, r.gpu_total, r.gpu_available) = next();
    }};
}
pub(crate) use set_limits;

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ty: ResourceType) -> usize {
        ResourceType::ALL.iter().position(|t| *t == ty).unwrap()
    }

    #[test]
    fn display_rules() {
        let gib = BYTES_PER_GIB;
        let mut limits = [20; 17];
        let mut totals = [None; 17];
        limits[at(ResourceType::Volume)] = UNLIMITED;
        limits[at(ResourceType::PrimaryStorage)] = 5 * gib;
        totals[at(ResourceType::PrimaryStorage)] = Some(gib + 1);
        limits[at(ResourceType::SecondaryStorage)] = 400 * gib;
        let d = display(&limits, &totals, false, None);
        let shown = |ty| d.types[at(ty)].clone();
        assert_eq!(
            shown(ResourceType::UserVm),
            Shown {
                limit: "20".into(),
                total: 0,
                available: "20".into()
            }
        );
        assert_eq!(shown(ResourceType::Volume).available, "Unlimited");
        assert_eq!(
            shown(ResourceType::PrimaryStorage),
            Shown {
                limit: "5".into(),
                total: 1,
                available: "4".into()
            }
        );
        assert_eq!(shown(ResourceType::SecondaryStorage).available, "400.0");
        assert_eq!(d.secondary_storage_total, 0.0);
        assert!(
            display(&limits, &totals, true, None)
                .types
                .iter()
                .all(|s| s.limit == "Unlimited")
        );
    }

    #[test]
    fn public_ips_are_capped_at_the_free_addresses() {
        let limits = [20; 17];
        let totals = [None; 17];
        let ip = at(ResourceType::PublicIp);
        // The baremetal account on a fresh install: 20 allowed, none free.
        assert_eq!(display(&limits, &totals, false, Some(0)).types[ip].available, "0");
        assert_eq!(display(&limits, &totals, false, Some(50)).types[ip].available, "20");
        let mut unlimited = limits;
        unlimited[ip] = UNLIMITED;
        assert_eq!(
            display(&unlimited, &totals, false, Some(0)).types[ip].available,
            "Unlimited"
        );
        // Even the full view shows the cap.
        assert_eq!(display(&limits, &totals, true, Some(3)).types[ip].available, "3");
    }
}
