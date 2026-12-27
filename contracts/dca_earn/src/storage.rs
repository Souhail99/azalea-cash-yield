use soroban_sdk::{Address, Env, Vec};

use crate::types::{Config, DataKey, Error, Strategy};

const DAY_IN_LEDGERS: u32 = 17_280; // about 5 seconds per ledger
const BUMP_THRESHOLD: u32 = 60 * DAY_IN_LEDGERS;
const BUMP_TO: u32 = 120 * DAY_IN_LEDGERS;

pub fn bump_instance(e: &Env) {
    e.storage().instance().extend_ttl(BUMP_THRESHOLD, BUMP_TO);
}

pub fn config(e: &Env) -> Config {
    e.storage().instance().get(&DataKey::Config).unwrap()
}

pub fn set_config(e: &Env, config: &Config) {
    e.storage().instance().set(&DataKey::Config, config);
}

pub fn vault_for(e: &Env, asset: &Address) -> Option<Address> {
    e.storage().instance().get(&DataKey::Vault(asset.clone()))
}

pub fn set_vault_for(e: &Env, asset: &Address, vault: &Option<Address>) {
    let key = DataKey::Vault(asset.clone());
    match vault {
        Some(v) => e.storage().instance().set(&key, v),
        None => e.storage().instance().remove(&key),
    }
}

pub fn next_id(e: &Env) -> u64 {
    e.storage().instance().get(&DataKey::NextId).unwrap_or(0)
}

pub fn strategy(e: &Env, id: u64) -> Option<Strategy> {
    e.storage().persistent().get(&DataKey::Strategy(id))
}

pub fn active_strategy(e: &Env, id: u64) -> Result<Strategy, Error> {
    let s = strategy(e, id).ok_or(Error::NotFound)?;
    if !s.active {
        return Err(Error::NotActive);
    }
    Ok(s)
}

pub fn save_strategy(e: &Env, id: u64, s: &Strategy) {
    let key = DataKey::Strategy(id);
    e.storage().persistent().set(&key, s);
    e.storage()
        .persistent()
        .extend_ttl(&key, BUMP_THRESHOLD, BUMP_TO);
}

/// Stores a new plan and adds its id to the list of its owner.
pub fn add_strategy(e: &Env, s: &Strategy) -> u64 {
    let id = next_id(e);
    e.storage().instance().set(&DataKey::NextId, &(id + 1));
    save_strategy(e, id, s);

    let key = DataKey::OwnerIds(s.owner.clone());
    let mut ids = ids_of(e, &s.owner);
    ids.push_back(id);
    e.storage().persistent().set(&key, &ids);
    e.storage()
        .persistent()
        .extend_ttl(&key, BUMP_THRESHOLD, BUMP_TO);
    id
}

pub fn ids_of(e: &Env, owner: &Address) -> Vec<u64> {
    e.storage()
        .persistent()
        .get(&DataKey::OwnerIds(owner.clone()))
        .unwrap_or(Vec::new(e))
}
