// SPDX-License-Identifier: Apache-2.0

//! Network context: networks, VPCs, IP addresses, firewall, NAT, load balancing, ACLs,
//! security groups, network offerings, IPv6, routing and DNS. Owns the tables behind them.
//!
//! So far one query, for `listCapabilities`: whether any network has security groups.

use sea_query::{Expr, ExprTrait, Query};
use stapelwolk_db::tables::cloud::{Networks, NtwkServiceMap};
use stapelwolk_db::{Db, DbError};

/// Networks in the database.
#[derive(Clone, Debug)]
pub struct Network {
    db: Db,
}

impl Network {
    /// Network on `db`.
    pub fn new(db: Db) -> Self {
        Network { db }
    }

    /// Whether a network that is not removed provides the `SecurityGroup` service, as
    /// `NetworkDao.listSecurityGroupEnabledNetworks` is non-empty.
    pub async fn security_groups_enabled(&self) -> Result<bool, DbError> {
        let query = Query::select()
            .column((Networks::Table, Networks::Id))
            .from(Networks::Table)
            .inner_join(
                NtwkServiceMap::Table,
                Expr::col((NtwkServiceMap::Table, NtwkServiceMap::NetworkId)).equals((Networks::Table, Networks::Id)),
            )
            .and_where(Expr::col((NtwkServiceMap::Table, NtwkServiceMap::Service)).eq("SecurityGroup"))
            .and_where(Expr::col((Networks::Table, Networks::Removed)).is_null())
            .limit(1)
            .to_owned();
        Ok(self.db.fetch_optional(&query).await?.is_some())
    }
}
