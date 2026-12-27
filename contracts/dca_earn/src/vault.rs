//! The waiting budget, lent through a DeFindex vault.
//!
//! Two things in the DeFindex code shaped this file:
//!
//! - the first deposit in an empty vault reports 1,000 more shares than the depositor gets;
//! - a withdrawal through the Blend strategy rounds down, so the amount it reports can be
//!   higher than the amount it pays.
//!
//! This contract holds the budgets of many plans in one balance. Trusting a reported number
//! would let one plan spend a few units of another, so both functions measure balances instead.
use soroban_sdk::{
    auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation},
    contractclient, token, vec, Address, Env, IntoVal, Symbol, Val, Vec,
};

use crate::types::Error;

/// The part of the DeFindex vault this contract calls. Shares are a SEP-41 token whose
/// contract is the vault itself.
#[contractclient(name = "VaultClient")]
#[allow(dead_code)]
pub trait Vault {
    // The real return value is a nested tuple. It is not used, so it stays a raw `Val`.
    fn deposit(
        e: Env,
        amounts_desired: Vec<i128>,
        amounts_min: Vec<i128>,
        from: Address,
        invest: bool,
    ) -> Val;
    fn withdraw(e: Env, df_amount: i128, min_amounts_out: Vec<i128>, from: Address) -> Val;
    fn get_asset_amounts_per_shares(e: Env, vault_shares: i128) -> Vec<i128>;
}

/// Lends `amount` of `asset` and returns the shares received.
pub fn lend(e: &Env, vault: &Address, asset: &Address, amount: i128) -> Result<i128, Error> {
    let this = e.current_contract_address();
    let shares = token::Client::new(e, vault);
    let before = shares.balance(&this);

    // The vault pulls the tokens from this contract with a plain transfer. Allow that single
    // transfer, for this amount, during the next call only.
    e.authorize_as_current_contract(vec![
        e,
        InvokerContractAuthEntry::Contract(SubContractInvocation {
            context: ContractContext {
                contract: asset.clone(),
                fn_name: Symbol::new(e, "transfer"),
                args: (this.clone(), vault.clone(), amount).into_val(e),
            },
            sub_invocations: vec![e],
        }),
    ]);
    VaultClient::new(e, vault).deposit(&vec![e, amount], &vec![e, amount], &this, &true);

    let minted = shares.balance(&this) - before;
    if minted <= 0 {
        return Err(Error::VaultReturnedNothing);
    }
    Ok(minted)
}

/// Burns `shares` and returns the units of `asset` that really arrived.
///
/// There is no minimum here on purpose. After a loss in the lending pool, the owner must still
/// be able to leave with what remains.
pub fn redeem(e: &Env, vault: &Address, asset: &Address, shares: i128) -> Result<i128, Error> {
    let this = e.current_contract_address();
    let token = token::Client::new(e, asset);
    let before = token.balance(&this);
    VaultClient::new(e, vault).withdraw(&shares, &vec![e, 0i128], &this);
    let received = token.balance(&this) - before;
    if received <= 0 {
        return Err(Error::VaultReturnedNothing);
    }
    Ok(received)
}

/// What `shares` are worth now, in the asset of the vault.
pub fn value_of(e: &Env, vault: &Address, shares: i128) -> i128 {
    if shares == 0 {
        return 0;
    }
    VaultClient::new(e, vault)
        .get_asset_amounts_per_shares(&shares)
        .get(0)
        .unwrap_or(0)
}
