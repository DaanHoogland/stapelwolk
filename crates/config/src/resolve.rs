// SPDX-License-Identifier: Apache-2.0

//! Resolving a setting's value, as CloudStack 24.0 does it.
//!
//! - **Global** (`ConfigKey.value()`): the `configuration` row's `value`, or, when that is
//!   `NULL`, its `default_value` (the key's default, which CloudStack stores there).
//! - **Account** (`AccountDetailsDaoImpl.getConfigValue`): the account's `account_details`
//!   row. Without one, and only if `enable.account.settings.for.domain` is on, the value of
//!   the account's domain, found by walking up the domains, but only if
//!   `enable.domain.settings.for.child.domain` is on too.
//! - **Domain** (`DomainDetailsDaoImpl.getConfigValue`): the domain's `domain_details` row,
//!   or, if `enable.domain.settings.for.child.domain` is on, the nearest ancestor's.
//! - **No value at the scope** (`ConfigKey.valueInGlobalOrAvailableParentScope`): a key with
//!   at most one scope takes the global value. A key with several walks the parent scopes
//!   (an account's parent is its domain; a domain's is global) and takes the value of the
//!   first one it has, else the global value.
//!
//! Values of `Hidden` and `Secure` settings are encrypted and reported as
//! [`ConfigError::Encrypted`] until `stapelwolk-crypto` can decrypt them. Not covered:
//! `ConfigKey`'s rarely used `multiplier` and `defaultValueIfEmpty`.

use std::future::Future;

use crate::{ConfigError, Scope};

/// A `configuration` row, as far as resolution needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobalRow {
    /// `value`
    pub value: Option<String>,
    /// `default_value`
    pub default_value: Option<String>,
    /// `category`; `Hidden` and `Secure` values are encrypted.
    pub category: String,
    /// `scope`: the bitmask of scopes the key can be set at.
    pub scope: i64,
}

/// The tables this crate owns: `configuration` and the detail tables of the scopes it reads.
pub trait Store {
    /// The `configuration` row of a setting.
    fn global(&self, name: &str) -> impl Future<Output = Result<Option<GlobalRow>, ConfigError>> + Send;
    /// The account's value in `account_details`.
    fn account_detail(
        &self,
        account_id: i64,
        name: &str,
    ) -> impl Future<Output = Result<Option<String>, ConfigError>> + Send;
    /// The domain's value in `domain_details`.
    fn domain_detail(
        &self,
        domain_id: i64,
        name: &str,
    ) -> impl Future<Output = Result<Option<String>, ConfigError>> + Send;
}

/// The account and domain tree, which `identity` owns. Removed accounts and domains are not
/// found, as CloudStack's `findById` leaves them out.
pub trait Hierarchy {
    /// The domain of an account.
    fn account_domain(&self, account_id: i64) -> impl Future<Output = Result<Option<i64>, ConfigError>> + Send;
    /// The parent of a domain; `None` for ROOT.
    fn parent_domain(&self, domain_id: i64) -> impl Future<Output = Result<Option<i64>, ConfigError>> + Send;
    /// Whether the domain exists.
    fn domain_exists(&self, domain_id: i64) -> impl Future<Output = Result<bool, ConfigError>> + Send;
}

/// Reads settings.
pub struct Settings<S, H> {
    store: S,
    hierarchy: H,
}

const ACCOUNT_SETTINGS_FOR_DOMAIN: &str = "enable.account.settings.for.domain";
const DOMAIN_SETTINGS_FOR_CHILD_DOMAIN: &str = "enable.domain.settings.for.child.domain";

impl<S: Store + Sync, H: Hierarchy + Sync> Settings<S, H> {
    /// Settings over `store`, with `hierarchy` for the account and domain tree.
    pub fn new(store: S, hierarchy: H) -> Self {
        Settings { store, hierarchy }
    }

    /// The global value, or `None` for a setting the database does not have.
    pub async fn global(&self, name: &str) -> Result<Option<String>, ConfigError> {
        match self.store.global(name).await? {
            None => Ok(None),
            Some(row) => global_value(name, &row).map(Some),
        }
    }

    /// The `value` column alone, without the default, as `ConfigurationDao.getValue` returns
    /// it. Some CloudStack code reads settings this way instead of through `ConfigKey`.
    pub async fn raw(&self, name: &str) -> Result<Option<String>, ConfigError> {
        match self.store.global(name).await? {
            None => Ok(None),
            Some(row) if matches!(row.category.as_str(), "Hidden" | "Secure") => {
                Err(ConfigError::Encrypted(name.into()))
            }
            Some(row) => Ok(row.value),
        }
    }

    /// The value at `scope` for the entity `id`, falling back as CloudStack does.
    pub async fn in_scope(&self, name: &str, scope: Scope, id: i64) -> Result<Option<String>, ConfigError> {
        let Some(row) = self.store.global(name).await? else {
            return Ok(None);
        };
        let global = global_value(name, &row)?;
        let scopes = Scope::decode(row.scope);
        let mut current = (scope, id);
        'scopes: loop {
            let found = match current.0 {
                Scope::Global => return Ok(Some(global)),
                Scope::Account => self.account_value(current.1, name).await?,
                Scope::Domain => self.domain_value(current.1, name).await?,
                other => return Err(ConfigError::UnsupportedScope(other)),
            };
            if let Some(v) = found {
                return Ok(Some(v));
            }
            // valueInGlobalOrAvailableParentScope: walk up to the first parent scope the key
            // can be set at, passing scopes it cannot.
            if scopes.len() <= 1 {
                return Ok(Some(global));
            }
            let mut walk = current;
            while let Some(parent) = self.parent(walk).await? {
                if scopes.contains(&parent.0) {
                    current = parent;
                    continue 'scopes;
                }
                walk = parent;
            }
            return Ok(Some(global));
        }
    }

    /// The parent scope and entity, as the scoped storages' `getParentScope` give them.
    async fn parent(&self, (scope, id): (Scope, i64)) -> Result<Option<(Scope, i64)>, ConfigError> {
        Ok(match scope {
            Scope::Account => self.hierarchy.account_domain(id).await?.map(|d| (Scope::Domain, d)),
            _ => None,
        })
    }

    async fn flag(&self, name: &str) -> Result<bool, ConfigError> {
        Ok(self.global(name).await?.is_some_and(|v| v.eq_ignore_ascii_case("true")))
    }

    async fn account_value(&self, account_id: i64, name: &str) -> Result<Option<String>, ConfigError> {
        if let Some(v) = self.store.account_detail(account_id, name).await? {
            return Ok(Some(v));
        }
        if !self.flag(ACCOUNT_SETTINGS_FOR_DOMAIN).await? || !self.flag(DOMAIN_SETTINGS_FOR_CHILD_DOMAIN).await? {
            return Ok(None);
        }
        match self.hierarchy.account_domain(account_id).await? {
            Some(domain) => self.domain_chain(domain, name).await,
            None => Ok(None),
        }
    }

    async fn domain_value(&self, domain_id: i64, name: &str) -> Result<Option<String>, ConfigError> {
        if !self.flag(DOMAIN_SETTINGS_FOR_CHILD_DOMAIN).await? {
            return self.store.domain_detail(domain_id, name).await;
        }
        if !self.hierarchy.domain_exists(domain_id).await? {
            return Ok(None);
        }
        self.domain_chain(domain_id, name).await
    }

    /// The value of the domain or its nearest ancestor that has one.
    async fn domain_chain(&self, domain_id: i64, name: &str) -> Result<Option<String>, ConfigError> {
        let mut domain = Some(domain_id);
        while let Some(d) = domain {
            if let Some(v) = self.store.domain_detail(d, name).await? {
                return Ok(Some(v));
            }
            domain = self.hierarchy.parent_domain(d).await?;
        }
        Ok(None)
    }

    /// A boolean setting, as `Boolean.valueOf`: true only for `true` in any case.
    pub async fn bool(&self, name: &str) -> Result<Option<bool>, ConfigError> {
        Ok(self.global(name).await?.map(|v| v.eq_ignore_ascii_case("true")))
    }

    /// A boolean setting at a scope.
    pub async fn bool_in(&self, name: &str, scope: Scope, id: i64) -> Result<Option<bool>, ConfigError> {
        Ok(self
            .in_scope(name, scope, id)
            .await?
            .map(|v| v.eq_ignore_ascii_case("true")))
    }

    /// An integer setting, as `Integer.parseInt`.
    pub async fn i32(&self, name: &str) -> Result<Option<i32>, ConfigError> {
        self.global(name).await?.map(|v| parse(name, v, "int")).transpose()
    }

    /// A long setting, as `Long.parseLong`.
    pub async fn i64(&self, name: &str) -> Result<Option<i64>, ConfigError> {
        self.global(name).await?.map(|v| parse(name, v, "long")).transpose()
    }
}

fn parse<T: std::str::FromStr>(name: &str, value: String, ty: &'static str) -> Result<T, ConfigError> {
    value.parse().map_err(|_| ConfigError::Parse {
        name: name.to_string(),
        value,
        ty,
    })
}

fn global_value(name: &str, row: &GlobalRow) -> Result<String, ConfigError> {
    if matches!(row.category.as_str(), "Hidden" | "Secure") {
        return Err(ConfigError::Encrypted(name.to_string()));
    }
    Ok(row
        .value
        .clone()
        .or_else(|| row.default_value.clone())
        .unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[derive(Default)]
    struct Mem {
        global: HashMap<String, GlobalRow>,
        accounts: HashMap<(i64, String), String>,
        domains: HashMap<(i64, String), String>,
        account_domain: HashMap<i64, i64>,
        parent: HashMap<i64, i64>,
    }

    impl Mem {
        fn set(&mut self, name: &str, value: Option<&str>, default: &str, scope: i64) {
            let row = GlobalRow {
                value: value.map(String::from),
                default_value: Some(default.into()),
                category: "Advanced".into(),
                scope,
            };
            self.global.insert(name.into(), row);
        }
    }

    impl Store for &Mem {
        async fn global(&self, name: &str) -> Result<Option<GlobalRow>, ConfigError> {
            Ok(self.global.get(name).cloned())
        }
        async fn account_detail(&self, id: i64, name: &str) -> Result<Option<String>, ConfigError> {
            Ok(self.accounts.get(&(id, name.to_string())).cloned())
        }
        async fn domain_detail(&self, id: i64, name: &str) -> Result<Option<String>, ConfigError> {
            Ok(self.domains.get(&(id, name.to_string())).cloned())
        }
    }

    impl Hierarchy for &Mem {
        async fn account_domain(&self, id: i64) -> Result<Option<i64>, ConfigError> {
            Ok(self.account_domain.get(&id).copied())
        }
        async fn parent_domain(&self, id: i64) -> Result<Option<i64>, ConfigError> {
            Ok(self.parent.get(&id).copied())
        }
        async fn domain_exists(&self, id: i64) -> Result<bool, ConfigError> {
            Ok(id == 1 || self.parent.contains_key(&id))
        }
    }

    const ACCOUNT: i64 = Scope::Account.bit() as i64;
    const DOMAIN: i64 = Scope::Domain.bit() as i64;

    /// ROOT (1) > d2 > d3; account 10 in d3.
    fn tree() -> Mem {
        let mut m = Mem::default();
        m.parent.insert(2, 1);
        m.parent.insert(3, 2);
        m.account_domain.insert(10, 3);
        m.set(ACCOUNT_SETTINGS_FOR_DOMAIN, None, "false", 1);
        m.set(DOMAIN_SETTINGS_FOR_CHILD_DOMAIN, None, "false", 1);
        m
    }

    fn block<F: Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn global_value_falls_back_to_the_default() {
        let mut m = tree();
        m.set("a", Some("x"), "d", 1);
        m.set("b", None, "d", 1);
        let s = Settings::new(&m, &m);
        assert_eq!(block(s.global("a")).unwrap().as_deref(), Some("x"));
        assert_eq!(block(s.global("b")).unwrap().as_deref(), Some("d"));
        assert_eq!(block(s.global("missing")).unwrap(), None);
        assert_eq!(block(s.raw("b")).unwrap(), None, "raw has no default");
    }

    #[test]
    fn encrypted_categories_are_refused() {
        let mut m = tree();
        m.global.insert(
            "secret".into(),
            GlobalRow {
                value: Some("enc".into()),
                default_value: None,
                category: "Secure".into(),
                scope: 1,
            },
        );
        let s = Settings::new(&m, &m);
        assert!(matches!(block(s.global("secret")), Err(ConfigError::Encrypted(_))));
    }

    #[test]
    fn account_value_then_global() {
        let mut m = tree();
        m.set("k", Some("global"), "d", ACCOUNT);
        m.accounts.insert((11, "k".into()), "acct".into());
        m.domains.insert((3, "k".into()), "dom".into());
        let s = Settings::new(&m, &m);
        assert_eq!(
            block(s.in_scope("k", Scope::Account, 11)).unwrap().as_deref(),
            Some("acct")
        );
        // Domain values are not inherited while the switches are off.
        assert_eq!(
            block(s.in_scope("k", Scope::Account, 10)).unwrap().as_deref(),
            Some("global")
        );
    }

    #[test]
    fn domain_inheritance_needs_both_switches() {
        let mut m = tree();
        m.set("k", Some("global"), "d", ACCOUNT);
        m.domains.insert((2, "k".into()), "d2".into());
        m.set(ACCOUNT_SETTINGS_FOR_DOMAIN, Some("true"), "false", 1);
        {
            let s = Settings::new(&m, &m);
            // Only the first switch: Java still returns no account value.
            assert_eq!(
                block(s.in_scope("k", Scope::Account, 10)).unwrap().as_deref(),
                Some("global")
            );
        }
        m.set(DOMAIN_SETTINGS_FOR_CHILD_DOMAIN, Some("TRUE"), "false", 1);
        let s = Settings::new(&m, &m);
        assert_eq!(
            block(s.in_scope("k", Scope::Account, 10)).unwrap().as_deref(),
            Some("d2")
        );
        assert_eq!(block(s.in_scope("k", Scope::Domain, 3)).unwrap().as_deref(), Some("d2"));
    }

    #[test]
    fn keys_with_several_scopes_fall_back_through_parents() {
        let mut m = tree();
        m.set("k", Some("global"), "d", ACCOUNT | DOMAIN);
        m.domains.insert((3, "k".into()), "d3".into());
        let s = Settings::new(&m, &m);
        // No account value; the account's domain (3) has one.
        assert_eq!(
            block(s.in_scope("k", Scope::Account, 10)).unwrap().as_deref(),
            Some("d3")
        );
        // A single-scope key does not look at the domain.
        m.set("k", Some("global"), "d", ACCOUNT);
        let s = Settings::new(&m, &m);
        assert_eq!(
            block(s.in_scope("k", Scope::Account, 10)).unwrap().as_deref(),
            Some("global")
        );
    }

    #[test]
    fn typed_values_parse_as_java_does() {
        let mut m = tree();
        m.set("flag", Some("TRUE"), "false", 1);
        m.set("num", Some("720"), "0", 1);
        m.set("bad", Some(" 1"), "0", 1);
        let s = Settings::new(&m, &m);
        assert_eq!(block(s.bool("flag")).unwrap(), Some(true));
        assert_eq!(block(s.i32("num")).unwrap(), Some(720));
        assert!(matches!(block(s.i32("bad")), Err(ConfigError::Parse { .. })));
    }
}
