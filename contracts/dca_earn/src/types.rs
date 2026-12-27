use soroban_sdk::{contracterror, contracttype, Address};

/// One recurring order plan.
#[derive(Clone, Debug, PartialEq)]
#[contracttype]
pub struct Strategy {
    pub owner: Address,
    pub sell_asset: Address,
    pub buy_asset: Address,
    pub amount_per_order: i128,
    pub orders_total: u32,
    pub orders_done: u32,
    pub interval_seconds: u64,
    pub next_order_at: u64,
    /// Vault that lends the waiting budget. `None`: the budget stays in this contract.
    /// Fixed at creation, so an admin change never moves an existing plan.
    pub vault: Option<Address>,
    /// Vault shares that belong to this plan.
    pub shares: i128,
    /// Units of `sell_asset` held here for this plan. Without a vault it is the whole
    /// remaining budget. With a vault it is only the next order, once taken out.
    pub idle: i128,
    /// Interest realised so far, in `sell_asset`. Slightly negative values are rounding.
    pub yield_earned: i128,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq)]
#[contracttype]
pub struct Config {
    pub admin: Address,
    pub keeper: Address,
    pub treasury: Address,
    pub router: Address,
    /// Creation fee in basis points, taken once on the budget.
    pub fee_bps: u32,
}

#[derive(Clone, Debug)]
#[contracttype]
pub enum DataKey {
    Config,
    NextId,
    /// Vault accepted for new plans that sell this asset.
    Vault(Address),
    Strategy(u64),
    /// Ids of the plans of one owner.
    OwnerIds(Address),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[contracterror]
pub enum Error {
    NotFound = 1,
    NotActive = 2,
    NotDue = 3,
    BadParams = 4,
    FeeTooHigh = 5,
    /// The vault in the call is not the one accepted for this asset.
    VaultNotAccepted = 6,
    /// The vault minted no share or paid nothing back.
    VaultReturnedNothing = 7,
    /// There is nothing to take out of the vault for the next order.
    NothingToPrepare = 8,
}
