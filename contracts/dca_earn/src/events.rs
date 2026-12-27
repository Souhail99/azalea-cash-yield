//! Events, indexed by plan id. The web page reads them to link each order to its transaction.
use soroban_sdk::{contractevent, Address};

#[contractevent(topics = ["created"])]
pub struct Created {
    #[topic]
    pub id: u64,
    pub owner: Address,
    pub budget: i128,
    pub fee: i128,
    pub shares: i128,
}

/// The next order was taken out of the vault, in its own transaction.
#[contractevent(topics = ["prepared"])]
pub struct Prepared {
    #[topic]
    pub id: u64,
    pub amount: i128,
}

#[contractevent(topics = ["order"])]
pub struct Order {
    #[topic]
    pub id: u64,
    pub number: u32,
    pub amount_in: i128,
    pub amount_out: i128,
    /// Interest realised by the plan so far.
    pub yield_earned: i128,
}

#[contractevent(topics = ["stopped"])]
pub struct Stopped {
    #[topic]
    pub id: u64,
    pub amount: i128,
    pub yield_earned: i128,
}

#[contractevent(topics = ["left_in_shares"])]
pub struct LeftInShares {
    #[topic]
    pub id: u64,
    pub amount: i128,
    pub shares: i128,
}
