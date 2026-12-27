//! AzaleaEarn: recurring orders on Stellar whose waiting budget earns interest.
//!
//! A user deposits the whole budget of a DCA plan at the start, and most of it waits for weeks.
//! Here the waiting part is lent through a DeFindex vault (Blend behind it). Before each order,
//! the contract takes out one share of the position and swaps it on Soroswap:
//!
//! ```text
//! create_strategy   owner -> contract -> vault        (first order stays here, it is due now)
//! execute_order     vault -> contract -> Soroswap -> owner
//! withdraw_remaining  vault -> contract -> owner      (budget and interest, at any time)
//! withdraw_in_shares  contract -> owner               (vault shares, if the pool has no cash)
//! ```
//!
//! Each order takes `shares / orders left`, so interest is never left over: it makes the next
//! orders a little larger.
#![no_std]

mod events;
mod storage;
mod swap;
mod types;
mod vault;

pub use types::{Config, DataKey, Error, Strategy};

use events::{Created, LeftInShares, Order, Prepared, Stopped};
use soroban_sdk::{contract, contractimpl, panic_with_error, token, Address, Env, Vec};

/// `min_price` is the number of units bought for one unit sold, multiplied by this.
pub const PRICE_SCALE: i128 = 1_000_000_000_000;
const MAX_FEE_BPS: u32 = 100; // 1%
const MIN_AMOUNT_PER_ORDER: i128 = 10_000; // 0.001 token with 7 decimals
const MAX_ORDERS: u32 = 1_000;
const MIN_INTERVAL: u64 = 60;
const MAX_INTERVAL: u64 = 366 * 86_400;
const MAX_PAGE: u32 = 50;

#[contract]
pub struct AzaleaEarn;

#[contractimpl]
impl AzaleaEarn {
    /// Runs once, in the deployment transaction. Nobody can initialise the contract first.
    pub fn __constructor(
        e: Env,
        admin: Address,
        keeper: Address,
        treasury: Address,
        router: Address,
        fee_bps: u32,
    ) {
        if fee_bps > MAX_FEE_BPS {
            panic_with_error!(&e, Error::FeeTooHigh);
        }
        storage::set_config(
            &e,
            &Config {
                admin,
                keeper,
                treasury,
                router,
                fee_bps,
            },
        );
    }

    // ---- owner ----

    /// Creates a plan. The owner's signature covers two transfers: the budget to this contract
    /// and the fee to the treasury.
    ///
    /// `vault` turns lending on. It must be the vault accepted for `sell_asset`: passing the
    /// address makes it part of what the owner signs.
    #[allow(clippy::too_many_arguments)]
    pub fn create_strategy(
        e: Env,
        owner: Address,
        sell_asset: Address,
        buy_asset: Address,
        amount_per_order: i128,
        orders_total: u32,
        interval_seconds: u64,
        vault: Option<Address>,
    ) -> Result<u64, Error> {
        owner.require_auth();
        storage::bump_instance(&e);
        if amount_per_order < MIN_AMOUNT_PER_ORDER
            || orders_total == 0
            || orders_total > MAX_ORDERS
            || !(MIN_INTERVAL..=MAX_INTERVAL).contains(&interval_seconds)
            || sell_asset == buy_asset
        {
            return Err(Error::BadParams);
        }
        if vault.is_some() && vault != storage::vault_for(&e, &sell_asset) {
            return Err(Error::VaultNotAccepted);
        }

        let cfg = storage::config(&e);
        let budget = amount_per_order
            .checked_mul(orders_total as i128)
            .ok_or(Error::BadParams)?;
        let fee = budget
            .checked_mul(cfg.fee_bps as i128)
            .ok_or(Error::BadParams)?
            / 10_000;

        let token = token::Client::new(&e, &sell_asset);
        token.transfer(&owner, &e.current_contract_address(), &budget);
        if fee > 0 {
            token.transfer(&owner, &cfg.treasury, &fee);
        }

        // The first order is due now, so only the following ones are lent.
        let mut idle = budget;
        let mut shares = 0;
        if let Some(v) = &vault {
            let waiting = budget - amount_per_order;
            if waiting > 0 {
                shares = vault::lend(&e, v, &sell_asset, waiting)?;
                idle = amount_per_order;
            }
        }

        let id = storage::add_strategy(
            &e,
            &Strategy {
                owner: owner.clone(),
                sell_asset,
                buy_asset,
                amount_per_order,
                orders_total,
                orders_done: 0,
                interval_seconds,
                next_order_at: e.ledger().timestamp(),
                vault,
                shares,
                idle,
                yield_earned: 0,
                active: true,
            },
        );
        Created {
            id,
            owner,
            budget,
            fee,
            shares,
        }
        .publish(&e);
        Ok(id)
    }

    /// Stops the plan and returns everything left: unspent budget and interest.
    pub fn withdraw_remaining(e: Env, id: u64) -> Result<i128, Error> {
        let mut s = storage::active_strategy(&e, id)?;
        s.owner.require_auth();
        storage::bump_instance(&e);

        let mut amount = s.idle;
        if s.shares > 0 {
            let vault = s.vault.clone().ok_or(Error::BadParams)?;
            let lent = s.amount_per_order * lent_orders(&s);
            let received = vault::redeem(&e, &vault, &s.sell_asset, s.shares)?;
            s.yield_earned += received - lent;
            amount += received;
        }
        s.idle = 0;
        s.shares = 0;
        s.active = false;
        storage::save_strategy(&e, id, &s);

        if amount > 0 {
            token::Client::new(&e, &s.sell_asset).transfer(
                &e.current_contract_address(),
                &s.owner,
                &amount,
            );
        }
        Stopped {
            id,
            amount,
            yield_earned: s.yield_earned,
        }
        .publish(&e);
        Ok(amount)
    }

    /// Way out when the lending pool has no cash: stops the plan and hands the vault shares to
    /// the owner, who can redeem them later without this contract. Returns the shares sent.
    pub fn withdraw_in_shares(e: Env, id: u64) -> Result<i128, Error> {
        let mut s = storage::active_strategy(&e, id)?;
        s.owner.require_auth();
        storage::bump_instance(&e);

        let (idle, shares) = (s.idle, s.shares);
        s.idle = 0;
        s.shares = 0;
        s.active = false;
        storage::save_strategy(&e, id, &s);

        let this = e.current_contract_address();
        if idle > 0 {
            token::Client::new(&e, &s.sell_asset).transfer(&this, &s.owner, &idle);
        }
        if shares > 0 {
            let vault = s.vault.clone().ok_or(Error::BadParams)?;
            token::Client::new(&e, &vault).transfer(&this, &s.owner, &shares);
        }
        LeftInShares {
            id,
            amount: idle,
            shares,
        }
        .publish(&e);
        Ok(shares)
    }

    // ---- keeper ----

    /// Runs one due order: takes the money out of the vault if needed, swaps it and sends the
    /// result to the owner. The keeper chooses only `min_price` (see `PRICE_SCALE`).
    ///
    /// It is a price and not an amount because the size of an order includes interest, which is
    /// known only when the transaction runs.
    pub fn execute_order(e: Env, id: u64, min_price: i128) -> Result<i128, Error> {
        let cfg = storage::config(&e);
        cfg.keeper.require_auth();
        storage::bump_instance(&e);
        if min_price <= 0 {
            return Err(Error::BadParams);
        }
        let mut s = due_strategy(&e, id)?;

        if s.idle == 0 {
            take_next_order(&e, &mut s)?;
        }
        let amount_in = if s.vault.is_some() {
            s.idle
        } else {
            s.amount_per_order
        };
        let min_out = amount_in.checked_mul(min_price).ok_or(Error::BadParams)? / PRICE_SCALE;
        let amount_out = swap::swap(
            &e,
            &cfg.router,
            &s.sell_asset,
            &s.buy_asset,
            amount_in,
            min_out,
        );
        token::Client::new(&e, &s.buy_asset).transfer(
            &e.current_contract_address(),
            &s.owner,
            &amount_out,
        );

        s.idle -= amount_in;
        s.orders_done += 1;
        s.next_order_at = e.ledger().timestamp() + s.interval_seconds;
        s.active = s.orders_done < s.orders_total;
        storage::save_strategy(&e, id, &s);
        Order {
            id,
            number: s.orders_done,
            amount_in,
            amount_out,
            yield_earned: s.yield_earned,
        }
        .publish(&e);
        Ok(amount_out)
    }

    /// Takes a due order out of the vault without swapping. `execute_order` does it on its own:
    /// this is for the case where both steps are too heavy for one transaction.
    pub fn prepare_order(e: Env, id: u64) -> Result<i128, Error> {
        storage::config(&e).keeper.require_auth();
        storage::bump_instance(&e);
        let mut s = due_strategy(&e, id)?;
        if s.idle > 0 {
            return Err(Error::NothingToPrepare);
        }
        take_next_order(&e, &mut s)?;
        storage::save_strategy(&e, id, &s);
        Prepared { id, amount: s.idle }.publish(&e);
        Ok(s.idle)
    }

    // ---- views ----

    pub fn get_strategy(e: Env, id: u64) -> Option<Strategy> {
        storage::strategy(&e, id)
    }

    /// Plans `start`, `start + 1`, ... (at most 50). Ids have no gaps, up to `next_id`.
    pub fn get_strategies(e: Env, start: u64, limit: u32) -> Vec<(u64, Strategy)> {
        let mut page = Vec::new(&e);
        let end = start
            .saturating_add(limit.min(MAX_PAGE) as u64)
            .min(storage::next_id(&e));
        for id in start..end {
            if let Some(s) = storage::strategy(&e, id) {
                page.push_back((id, s));
            }
        }
        page
    }

    pub fn next_id(e: Env) -> u64 {
        storage::next_id(&e)
    }

    pub fn ids_of(e: Env, owner: Address) -> Vec<u64> {
        storage::ids_of(&e, &owner)
    }

    /// What the owner would get back now, with the interest not yet realised.
    pub fn current_value(e: Env, id: u64) -> Result<i128, Error> {
        let s = storage::strategy(&e, id).ok_or(Error::NotFound)?;
        let lent = match &s.vault {
            Some(v) => vault::value_of(&e, v, s.shares),
            None => 0,
        };
        Ok(s.idle + lent)
    }

    pub fn get_config(e: Env) -> Config {
        storage::config(&e)
    }

    pub fn get_vault(e: Env, asset: Address) -> Option<Address> {
        storage::vault_for(&e, &asset)
    }

    // ---- admin: no function here takes money out of a plan ----

    /// Accepts a vault for new plans that sell `asset`, or turns lending off with `None`.
    pub fn set_vault(e: Env, asset: Address, vault: Option<Address>) {
        storage::config(&e).admin.require_auth();
        storage::bump_instance(&e);
        storage::set_vault_for(&e, &asset, &vault);
    }

    pub fn set_keeper(e: Env, keeper: Address) {
        let mut cfg = storage::config(&e);
        cfg.admin.require_auth();
        cfg.keeper = keeper;
        storage::set_config(&e, &cfg);
    }

    pub fn set_treasury(e: Env, treasury: Address) {
        let mut cfg = storage::config(&e);
        cfg.admin.require_auth();
        cfg.treasury = treasury;
        storage::set_config(&e, &cfg);
    }

    /// Applies to plans created afterwards.
    pub fn set_fee_bps(e: Env, fee_bps: u32) -> Result<(), Error> {
        let mut cfg = storage::config(&e);
        cfg.admin.require_auth();
        if fee_bps > MAX_FEE_BPS {
            return Err(Error::FeeTooHigh);
        }
        cfg.fee_bps = fee_bps;
        storage::set_config(&e, &cfg);
        Ok(())
    }

    /// The new admin signs too, so the role can't go to an address nobody controls.
    pub fn transfer_admin(e: Env, new_admin: Address) {
        let mut cfg = storage::config(&e);
        cfg.admin.require_auth();
        new_admin.require_auth();
        cfg.admin = new_admin;
        storage::set_config(&e, &cfg);
    }
}

fn due_strategy(e: &Env, id: u64) -> Result<Strategy, Error> {
    let s = storage::active_strategy(e, id)?;
    if e.ledger().timestamp() < s.next_order_at {
        return Err(Error::NotDue);
    }
    Ok(s)
}

/// Orders whose money is still in the vault.
fn lent_orders(s: &Strategy) -> i128 {
    let left = (s.orders_total - s.orders_done) as i128;
    if s.idle > 0 {
        left - 1
    } else {
        left
    }
}

/// Moves the next order from the vault to `idle`: an equal part of the shares, all of them for
/// the last order.
fn take_next_order(e: &Env, s: &mut Strategy) -> Result<(), Error> {
    if s.shares <= 0 {
        return Err(Error::NothingToPrepare);
    }
    let vault = s.vault.clone().ok_or(Error::BadParams)?;
    let part = (s.shares / lent_orders(s)).max(1);
    let received = vault::redeem(e, &vault, &s.sell_asset, part)?;
    s.shares -= part;
    s.idle = received;
    s.yield_earned += received - s.amount_per_order;
    Ok(())
}

#[cfg(test)]
mod test;
