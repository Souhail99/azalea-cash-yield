//! Tests with a mock Soroswap router and a mock DeFindex vault.
//!
//! The mocks keep the behaviours of the real contracts that can break this one: both pull tokens
//! with a plain transfer, the vault reports 1,000 shares too many on its first deposit, and it
//! pays one unit less than it reports. `mock_all_auths` only covers signatures given on the
//! first call, so the authorisations this contract gives to the router and the vault are
//! really checked.
extern crate std;

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Ledger as _},
    token::{Client as Token, StellarAssetClient},
};

mod mock_router {
    use soroban_sdk::{contract, contractimpl, token, vec, Address, Env, Vec};

    #[contract]
    pub struct MockRouter;

    #[contractimpl]
    impl MockRouter {
        pub fn router_pair_for(e: Env, _token_a: Address, _token_b: Address) -> Address {
            e.current_contract_address()
        }

        /// Pays two units for one, from its own reserve.
        pub fn swap_exact_tokens_for_tokens(
            e: Env,
            amount_in: i128,
            amount_out_min: i128,
            path: Vec<Address>,
            to: Address,
            _deadline: u64,
        ) -> Vec<i128> {
            to.require_auth();
            let pair = e.current_contract_address();
            let out = amount_in * 2;
            assert!(out >= amount_out_min, "price");
            token::Client::new(&e, &path.get(0).unwrap()).transfer(&to, &pair, &amount_in);
            token::Client::new(&e, &path.get(1).unwrap()).transfer(&pair, &to, &out);
            vec![&e, amount_in, out]
        }
    }
}

mod mock_vault {
    use soroban_sdk::{contract, contractimpl, contracttype, token, vec, Address, Env, Vec};

    #[derive(Clone, Debug)]
    #[contracttype]
    pub enum Key {
        Asset,
        Supply,
        Frozen,
        Shares(Address),
    }

    #[contract]
    pub struct MockVault;

    fn supply(e: &Env) -> i128 {
        e.storage().instance().get(&Key::Supply).unwrap_or(0)
    }
    fn shares(e: &Env, id: &Address) -> i128 {
        e.storage()
            .persistent()
            .get(&Key::Shares(id.clone()))
            .unwrap_or(0)
    }
    fn set_shares(e: &Env, id: &Address, n: i128) {
        e.storage().persistent().set(&Key::Shares(id.clone()), &n);
    }
    fn asset(e: &Env) -> token::Client<'static> {
        let id: Address = e.storage().instance().get(&Key::Asset).unwrap();
        token::Client::new(e, &id)
    }

    #[contractimpl]
    impl MockVault {
        pub fn __constructor(e: Env, asset: Address) {
            e.storage().instance().set(&Key::Asset, &asset);
        }

        /// Like a lending pool whose cash is all borrowed.
        pub fn set_frozen(e: Env, frozen: bool) {
            e.storage().instance().set(&Key::Frozen, &frozen);
        }

        /// Bad debt: part of the money is gone.
        pub fn lose(e: Env, amount: i128, to: Address) {
            asset(&e).transfer(&e.current_contract_address(), &to, &amount);
        }

        pub fn deposit(
            e: Env,
            amounts_desired: Vec<i128>,
            _amounts_min: Vec<i128>,
            from: Address,
            _invest: bool,
        ) -> (Vec<i128>, i128, Option<Vec<i128>>) {
            from.require_auth();
            let this = e.current_contract_address();
            let amount = amounts_desired.get(0).unwrap();
            let total = asset(&e).balance(&this);
            let minted = if supply(&e) == 0 {
                amount
            } else {
                amount * supply(&e) / total
            };
            asset(&e).transfer(&from, &this, &amount);
            let received = if supply(&e) == 0 {
                minted - 1_000
            } else {
                minted
            };
            set_shares(&e, &from, shares(&e, &from) + received);
            e.storage()
                .instance()
                .set(&Key::Supply, &(supply(&e) + minted));
            (amounts_desired, minted, None)
        }

        pub fn withdraw(
            e: Env,
            df_amount: i128,
            min_amounts_out: Vec<i128>,
            from: Address,
        ) -> Vec<i128> {
            from.require_auth();
            assert!(
                !e.storage().instance().get(&Key::Frozen).unwrap_or(false),
                "no cash"
            );
            assert!(df_amount > 0 && df_amount <= shares(&e, &from), "shares");
            let this = e.current_contract_address();
            let amount = asset(&e).balance(&this) * df_amount / supply(&e);
            assert!(amount >= min_amounts_out.get(0).unwrap(), "min");
            set_shares(&e, &from, shares(&e, &from) - df_amount);
            e.storage()
                .instance()
                .set(&Key::Supply, &(supply(&e) - df_amount));
            asset(&e).transfer(&this, &from, &(amount - 1));
            vec![&e, amount]
        }

        pub fn get_asset_amounts_per_shares(e: Env, vault_shares: i128) -> Vec<i128> {
            let total = asset(&e).balance(&e.current_contract_address());
            vec![&e, total * vault_shares / supply(&e)]
        }

        pub fn balance(e: Env, id: Address) -> i128 {
            shares(&e, &id)
        }

        pub fn transfer(e: Env, from: Address, to: Address, amount: i128) {
            from.require_auth();
            assert!(amount > 0 && amount <= shares(&e, &from), "shares");
            set_shares(&e, &from, shares(&e, &from) - amount);
            set_shares(&e, &to, shares(&e, &to) + amount);
        }
    }
}

const UNIT: i128 = 10_000_000;
const DAY: u64 = 86_400;
const ONE: i128 = PRICE_SCALE;

struct World {
    e: Env,
    dca: AzaleaEarnClient<'static>,
    vault: mock_vault::MockVaultClient<'static>,
    usdc: Token<'static>,
    usdc_admin: StellarAssetClient<'static>,
    xlm: Token<'static>,
    admin: Address,
    keeper: Address,
    treasury: Address,
    router: Address,
    owner: Address,
}

impl World {
    fn new() -> World {
        let e = Env::default();
        e.mock_all_auths();
        e.ledger().set_timestamp(1_000_000);
        let [admin, keeper, treasury, owner, issuer] = [(); 5].map(|_| Address::generate(&e));
        let usdc = e
            .register_stellar_asset_contract_v2(issuer.clone())
            .address();
        let xlm = e.register_stellar_asset_contract_v2(issuer).address();
        let router = e.register(mock_router::MockRouter, ());
        let vault = e.register(mock_vault::MockVault, (usdc.clone(),));
        let dca = e.register(
            AzaleaEarn,
            (
                admin.clone(),
                keeper.clone(),
                treasury.clone(),
                router.clone(),
                10u32,
            ),
        );
        StellarAssetClient::new(&e, &usdc).mint(&owner, &(1_000 * UNIT));
        StellarAssetClient::new(&e, &xlm).mint(&router, &(1_000_000 * UNIT));
        let w = World {
            dca: AzaleaEarnClient::new(&e, &dca),
            vault: mock_vault::MockVaultClient::new(&e, &vault),
            usdc: Token::new(&e, &usdc),
            usdc_admin: StellarAssetClient::new(&e, &usdc),
            xlm: Token::new(&e, &xlm),
            e,
            admin,
            keeper,
            treasury,
            router,
            owner,
        };
        w.dca
            .set_vault(&w.usdc.address, &Some(w.vault.address.clone()));
        w
    }

    /// `orders` orders of 10 USDC, one per day.
    fn plan(&self, orders: u32, lend: bool) -> u64 {
        let vault = if lend {
            Some(self.vault.address.clone())
        } else {
            None
        };
        self.dca.create_strategy(
            &self.owner,
            &self.usdc.address,
            &self.xlm.address,
            &(10 * UNIT),
            &orders,
            &DAY,
            &vault,
        )
    }

    fn wait(&self, seconds: u64) {
        self.e
            .ledger()
            .set_timestamp(self.e.ledger().timestamp() + seconds);
    }

    /// Interest: the vault now holds more for the same number of shares.
    fn interest(&self, amount: i128) {
        self.usdc_admin.mint(&self.vault.address, &amount);
    }

    fn get(&self, id: u64) -> Strategy {
        self.dca.get_strategy(&id).unwrap()
    }
}

/// The vault is never empty in production: the deployment script makes the first deposit.
fn seeded() -> World {
    let w = World::new();
    let seeder = Address::generate(&w.e);
    w.usdc_admin.mint(&seeder, &(100 * UNIT));
    let amounts = soroban_sdk::vec![&w.e, 100 * UNIT];
    w.vault.deposit(&amounts, &amounts, &seeder, &true);
    w
}

#[test]
fn a_plan_lends_what_waits_and_spends_the_interest() {
    let w = seeded();
    let id = w.plan(4, true);
    let s = w.get(id);
    assert_eq!(w.usdc.balance(&w.treasury), UNIT * 40 / 1_000); // 0.1%
    assert_eq!((s.idle, s.shares), (10 * UNIT, 30 * UNIT)); // only 3 of 4 orders are lent
    assert_eq!(w.usdc.balance(&w.dca.address), 10 * UNIT);

    // First order: nothing leaves the vault.
    assert_eq!(w.dca.execute_order(&id, &ONE), 20 * UNIT);
    assert_eq!(w.get(id).shares, 30 * UNIT);

    // 10% interest for everyone in the vault. Each next order is 10% larger.
    w.interest(13 * UNIT);
    assert_eq!(w.dca.current_value(&id), 33 * UNIT);
    for n in 2..=4u32 {
        w.wait(DAY);
        let out = w.dca.execute_order(&id, &ONE);
        assert!(
            out >= 22 * UNIT - 20 && out <= 22 * UNIT,
            "order {n}: {out}"
        );
    }
    let s = w.get(id);
    assert!(!s.active);
    assert_eq!((s.idle, s.shares, s.orders_done), (0, 0, 4));
    assert!(s.yield_earned > 3 * UNIT - 20 && s.yield_earned <= 3 * UNIT);
    assert_eq!(w.usdc.balance(&w.dca.address), 0); // nothing left behind
    assert_eq!(w.vault.balance(&w.dca.address), 0);
    assert!(w.xlm.balance(&w.owner) >= 86 * UNIT - 60);
}

#[test]
fn stopping_returns_the_budget_and_the_interest() {
    let w = seeded();
    let id = w.plan(4, true);
    w.dca.execute_order(&id, &ONE);
    w.interest(13 * UNIT);
    let before = w.usdc.balance(&w.owner);
    let back = w.dca.withdraw_remaining(&id);
    assert_eq!(back, 33 * UNIT - 1);
    assert_eq!(w.usdc.balance(&w.owner) - before, back);
    assert_eq!(w.get(id).yield_earned, 3 * UNIT - 1);
    assert_eq!(w.dca.try_withdraw_remaining(&id), Err(Ok(Error::NotActive)));
}

#[test]
fn stopping_before_the_first_order_returns_everything_but_the_fee() {
    let w = seeded();
    let start = w.usdc.balance(&w.owner);
    let id = w.plan(4, true);
    w.dca.withdraw_remaining(&id);
    assert_eq!(start - w.usdc.balance(&w.owner), UNIT * 40 / 1_000 + 1);
    assert_eq!(w.get(id).yield_earned, -1); // rounding, no interest yet
}

#[test]
fn without_a_vault_it_is_a_plain_dca() {
    let w = seeded();
    let id = w.plan(3, false);
    assert_eq!(w.usdc.balance(&w.dca.address), 30 * UNIT);
    w.dca.execute_order(&id, &ONE);
    assert_eq!(w.get(id).idle, 20 * UNIT);
    w.wait(DAY);
    assert_eq!(w.dca.execute_order(&id, &ONE), 20 * UNIT);
    assert_eq!(w.dca.withdraw_remaining(&id), 10 * UNIT);
    assert_eq!(w.get(id).yield_earned, 0);
}

#[test]
fn one_plan_never_spends_the_money_of_another() {
    // Empty vault: its first deposit reports 1,000 shares too many.
    let w = World::new();
    let a = w.plan(5, true);
    assert_eq!(w.get(a).shares, 40 * UNIT - 1_000);
    let b = w.plan(3, true);
    let c = w.plan(2, false);
    w.interest(7 * UNIT + 3);
    for _ in 0..5 {
        for id in [a, b] {
            if w.get(id).active {
                w.dca.execute_order(&id, &ONE);
            }
        }
        let (idle, shares) = [a, b, c].iter().fold((0, 0), |(i, s), id| {
            let p = w.get(*id);
            (i + p.idle, s + p.shares)
        });
        assert_eq!(w.usdc.balance(&w.dca.address), idle);
        assert_eq!(w.vault.balance(&w.dca.address), shares);
        w.wait(DAY);
    }
    assert_eq!(w.dca.withdraw_remaining(&c), 20 * UNIT);
}

#[test]
fn when_the_pool_has_no_cash_the_order_waits_and_the_owner_can_leave_in_shares() {
    let w = seeded();
    let id = w.plan(4, true);
    w.dca.execute_order(&id, &ONE);
    w.vault.set_frozen(&true);
    w.wait(DAY);
    let before = w.get(id);
    assert!(w.dca.try_execute_order(&id, &ONE).is_err());
    assert!(w.dca.try_withdraw_remaining(&id).is_err());
    assert_eq!(w.get(id), before); // nothing moved

    assert_eq!(w.dca.withdraw_in_shares(&id), 30 * UNIT);
    assert_eq!(w.vault.balance(&w.owner), 30 * UNIT);
    assert!(!w.get(id).active);

    // Later the owner redeems without this contract.
    w.vault.set_frozen(&false);
    w.vault
        .withdraw(&(30 * UNIT), &soroban_sdk::vec![&w.e, 0i128], &w.owner);
    assert_eq!(w.vault.balance(&w.owner), 0);
}

#[test]
fn leaving_in_shares_also_returns_the_order_already_taken_out() {
    let w = seeded();
    let id = w.plan(4, true);
    let before = w.usdc.balance(&w.owner);
    w.dca.withdraw_in_shares(&id);
    assert_eq!(w.usdc.balance(&w.owner) - before, 10 * UNIT);
    assert_eq!(w.usdc.balance(&w.dca.address), 0);
}

#[test]
fn an_order_can_be_split_in_two_transactions() {
    let w = seeded();
    let id = w.plan(3, true);
    assert_eq!(
        w.dca.try_prepare_order(&id),
        Err(Ok(Error::NothingToPrepare))
    );
    w.dca.execute_order(&id, &ONE);
    assert_eq!(w.dca.try_prepare_order(&id), Err(Ok(Error::NotDue)));
    w.wait(DAY);
    assert_eq!(w.dca.prepare_order(&id), 10 * UNIT - 1);
    assert_eq!(
        w.dca.try_prepare_order(&id),
        Err(Ok(Error::NothingToPrepare))
    );

    // Stopping between the two steps still returns everything.
    let before = w.usdc.balance(&w.owner);
    w.dca.withdraw_remaining(&id);
    assert_eq!(w.usdc.balance(&w.owner) - before, 20 * UNIT - 2);
    assert_eq!(w.get(id).yield_earned, -2);
}

#[test]
fn a_bad_price_or_an_early_order_changes_nothing() {
    let w = seeded();
    let id = w.plan(3, true);
    let before = w.get(id);
    assert!(w
        .dca
        .try_execute_order(&id, &(2 * ONE + ONE / 100))
        .is_err()); // the pool pays 2
    assert_eq!(w.dca.try_execute_order(&id, &0), Err(Ok(Error::BadParams)));
    assert_eq!(w.get(id), before);
    w.dca.execute_order(&id, &(2 * ONE));
    assert_eq!(w.dca.try_execute_order(&id, &ONE), Err(Ok(Error::NotDue)));

    // A refused swap also puts the money back in the vault.
    w.wait(DAY);
    let shares = w.vault.balance(&w.dca.address);
    assert!(w.dca.try_execute_order(&id, &(3 * ONE)).is_err());
    assert_eq!(w.vault.balance(&w.dca.address), shares);
}

#[test]
fn each_call_asks_for_the_right_signature() {
    let w = seeded();
    let id = w.plan(3, true);
    assert_eq!(w.e.auths()[0].0, w.owner);
    w.dca.execute_order(&id, &ONE);
    assert_eq!(w.e.auths()[0].0, w.keeper);
    w.dca.withdraw_remaining(&id);
    assert_eq!(w.e.auths()[0].0, w.owner);
    w.dca.set_fee_bps(&20);
    assert_eq!(w.e.auths()[0].0, w.admin);

    let id = w.plan(3, true);
    w.e.set_auths(&[]); // from here nobody signs
    assert!(w.dca.try_execute_order(&id, &ONE).is_err());
    assert!(w.dca.try_prepare_order(&id).is_err());
    assert!(w.dca.try_withdraw_remaining(&id).is_err());
    assert!(w.dca.try_withdraw_in_shares(&id).is_err());
    assert!(w.dca.try_set_vault(&w.usdc.address, &None).is_err());
    assert!(w.dca.try_set_keeper(&w.owner).is_err());
}

#[test]
fn bad_parameters_are_refused() {
    let w = seeded();
    let create = |sell: &Address,
                  buy: &Address,
                  amount: i128,
                  orders: u32,
                  every: u64,
                  v: &Option<Address>| {
        w.dca
            .try_create_strategy(&w.owner, sell, buy, &amount, &orders, &every, v)
    };
    let (usdc, xlm) = (&w.usdc.address, &w.xlm.address);
    for (amount, orders, every) in [
        (0, 3, DAY),
        (-UNIT, 3, DAY),
        (UNIT, 0, DAY),
        (UNIT, 1_001, DAY),
        (UNIT, 3, 59),
        (UNIT, 3, 400 * DAY),
        (i128::MAX, 3, DAY),
    ] {
        assert_eq!(
            create(usdc, xlm, amount, orders, every, &None),
            Err(Ok(Error::BadParams))
        );
    }
    assert_eq!(
        create(usdc, usdc, UNIT, 3, DAY, &None),
        Err(Ok(Error::BadParams))
    );

    // A vault that was not accepted, or the right vault for the wrong asset.
    let other = Some(w.router.clone());
    assert_eq!(
        create(usdc, xlm, UNIT, 3, DAY, &other),
        Err(Ok(Error::VaultNotAccepted))
    );
    let vault = Some(w.vault.address.clone());
    assert_eq!(
        create(xlm, usdc, UNIT, 3, DAY, &vault),
        Err(Ok(Error::VaultNotAccepted))
    );
    assert_eq!(w.dca.try_set_fee_bps(&101), Err(Ok(Error::FeeTooHigh)));
}

#[test]
fn turning_lending_off_keeps_existing_plans_working() {
    let w = seeded();
    let id = w.plan(3, true);
    w.dca.set_vault(&w.usdc.address, &None);
    w.dca.execute_order(&id, &ONE);
    w.wait(DAY);
    w.dca.execute_order(&id, &ONE);
    assert_eq!(w.dca.withdraw_remaining(&id), 10 * UNIT - 1);
}

#[test]
fn a_single_order_is_never_lent() {
    let w = seeded();
    let id = w.plan(1, true);
    assert_eq!((w.get(id).shares, w.get(id).idle), (0, 10 * UNIT));
    w.dca.execute_order(&id, &ONE);
    assert!(!w.get(id).active);
}

#[test]
fn plans_can_be_listed_by_page_and_by_owner() {
    let w = seeded();
    for _ in 0..3 {
        w.plan(2, false);
    }
    assert_eq!(w.dca.next_id(), 3);
    assert_eq!(w.dca.get_strategies(&1, &10).len(), 2);
    assert_eq!(w.dca.get_strategies(&0, &1).len(), 1);
    assert_eq!(w.dca.get_strategies(&9, &10).len(), 0);
    assert_eq!(w.dca.ids_of(&w.owner), soroban_sdk::vec![&w.e, 0u64, 1, 2]);
    assert!(w.dca.ids_of(&w.admin).is_empty());
}

#[test]
fn after_a_loss_orders_are_smaller_but_nothing_is_stuck() {
    let w = seeded();
    let id = w.plan(4, true);
    w.dca.execute_order(&id, &ONE);
    w.vault.lose(&(65 * UNIT), &w.admin); // half of the 130 lent
    w.wait(DAY);
    assert_eq!(w.dca.execute_order(&id, &ONE), 10 * UNIT - 2);
    assert_eq!(w.get(id).yield_earned, -5 * UNIT - 1);
    assert_eq!(w.dca.withdraw_remaining(&id), 10 * UNIT - 1);
}

/// Random calls, in a repeatable order. After each one, this contract holds exactly what the
/// plans say it holds, in tokens and in vault shares.
#[test]
fn random_calls_keep_the_books_balanced() {
    for seed in 1..=40u64 {
        let w = if seed % 4 == 0 {
            World::new()
        } else {
            seeded()
        };
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut next = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        for _ in 0..60 {
            let plans = w.dca.next_id();
            let id = if plans == 0 { 0 } else { next(plans) };
            match next(8) {
                0 | 1 if w.usdc.balance(&w.owner) > 100 * UNIT => {
                    w.plan(1 + next(8) as u32, next(4) != 0);
                }
                2 | 3 => {
                    let _ = w.dca.try_execute_order(&id, &ONE);
                }
                4 => {
                    let _ = w.dca.try_prepare_order(&id);
                }
                5 if next(3) == 0 => {
                    let _ = w.dca.try_withdraw_remaining(&id);
                }
                6 if next(4) == 0 => {
                    let _ = w.dca.try_withdraw_in_shares(&id);
                }
                _ => {
                    w.wait(DAY / 2);
                    w.interest(next(1_000_000) as i128);
                }
            }
            let (mut idle, mut shares) = (0, 0);
            for (_, s) in w.dca.get_strategies(&0, &50).iter() {
                assert!(s.idle >= 0 && s.shares >= 0 && s.orders_done <= s.orders_total);
                assert!(s.active || (s.idle == 0 && s.shares == 0));
                assert!(s.yield_earned >= -(s.orders_total as i128) - 1);
                idle += s.idle;
                shares += s.shares;
            }
            assert_eq!(w.usdc.balance(&w.dca.address), idle);
            assert_eq!(w.vault.balance(&w.dca.address), shares);
            assert_eq!(w.xlm.balance(&w.dca.address), 0);
        }
    }
}
