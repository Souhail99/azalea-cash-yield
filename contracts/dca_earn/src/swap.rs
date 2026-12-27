//! Swap through the Soroswap router. Same calls as the v1 contract that runs on mainnet.
use soroban_sdk::{
    auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation},
    contractclient, vec, Address, Env, IntoVal, Symbol, Vec,
};

const DEADLINE_SECONDS: u64 = 300;

#[contractclient(name = "RouterClient")]
#[allow(dead_code)]
pub trait Router {
    fn swap_exact_tokens_for_tokens(
        e: Env,
        amount_in: i128,
        amount_out_min: i128,
        path: Vec<Address>,
        to: Address,
        deadline: u64,
    ) -> Vec<i128>;
    fn router_pair_for(e: Env, token_a: Address, token_b: Address) -> Address;
}

/// Sells exactly `amount_in` and returns what was bought. Both sides use this contract's
/// balance: the router takes the input from `to` and pays the output to `to`. It reverts below
/// `min_out`.
pub fn swap(
    e: &Env,
    router: &Address,
    sell: &Address,
    buy: &Address,
    amount_in: i128,
    min_out: i128,
) -> i128 {
    let this = e.current_contract_address();
    let client = RouterClient::new(e, router);
    let pair = client.router_pair_for(sell, buy);

    e.authorize_as_current_contract(vec![
        e,
        InvokerContractAuthEntry::Contract(SubContractInvocation {
            context: ContractContext {
                contract: sell.clone(),
                fn_name: Symbol::new(e, "transfer"),
                args: (this.clone(), pair, amount_in).into_val(e),
            },
            sub_invocations: vec![e],
        }),
    ]);
    let amounts = client.swap_exact_tokens_for_tokens(
        &amount_in,
        &min_out,
        &vec![e, sell.clone(), buy.clone()],
        &this,
        &(e.ledger().timestamp() + DEADLINE_SECONDS),
    );
    amounts.last().unwrap_or(0)
}
