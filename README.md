# Azalea Cash Yield

**Recurring orders on Stellar whose waiting money earns interest.**

**Live demo:** https://azalea-cash-yield.vercel.app

**Demo video (56 s, no sound):** https://azalea-cash-yield.vercel.app/demo.mp4

Someone who buys 100 USDC of XLM every week for a year deposits 5,200 USDC on day one. On average half of it sits idle for the whole year. Azalea Cash Yield lends that waiting budget through a [DeFindex](https://docs.defindex.io) vault on [Blend](https://docs.blend.capital), takes back only what each order needs, and swaps it on [Soroswap](https://docs.soroswap.finance). The interest goes into the next orders, so they get slightly larger.

**Who it's for:** people who already buy a little crypto every week or month and pay for the whole plan up front. They keep the same habit, and the money that waits stops being idle.

**What's different:** lending idle cash is not new on Stellar, and neither are recurring orders. Here the two share one budget: each order takes out its part of the loan with the interest it earned, so later orders buy more, and the owner can still leave when the lending pool has no cash.

Built for [Stellar Hacks: Full Orbit](https://dorahacks.io/hackathon/stellar-hacks-full-orbit/detail). Testnet only, not audited.

## How to run

**See it.** This serves the demo page on your machine. It needs Python 3.9 or later and nothing else:

```bash
python3 tools/start.py                 # http://localhost:8000
```

Choose "Try with a test wallet": the page makes a throwaway testnet account and gets free test money, with no extension to install. Start a plan with one order every minute. The first order runs within a minute, and the interest is visible soon after. You can also connect [Varial](https://varialwallet.com) (formerly Freighter).

The orders are run by a keeper that we host. If the page says that an order is late, the keeper is down: deploy your own copy as below.

**Test it.** You need [Rust](https://www.rust-lang.org/tools/install) 1.91 or later, and Node 22 for the page's calculations:

```bash
cargo test
python3 -m unittest discover tools
node --test web/plan.test.js
```

**Deploy your own.** You also need the [Stellar CLI](https://developers.stellar.org/docs/tools/cli) 30 or later:

```bash
rustup target add wasm32v1-none
python3 tools/deploy.py                # accounts, test USDC, vault and contract on testnet
python3 tools/demo.py                  # one full plan in the terminal, about three minutes
python3 tools/start.py                 # the page, with your own keeper
```

There are no environment variables to set and no secret key in any file: the scripts create three test identities in the CLI's own key store. `demo.py` opens a plan of 4 orders, runs 2 of them, shows the interest and stops the plan.

Blend's testnet pool lends its own test USDC, not Circle's. The script asks Blend's faucet for some, and buys it on Soroswap with test XLM if the faucet is down.

To keep a keeper running on a server, see [`keeper-docker`](keeper-docker/compose.yml).

## Testnet deployment

<!-- deployment:start -->
| What | Testnet |
| --- | --- |
| AzaleaEarn contract | [`CBU5SXP7X2GZ5UWYH7T4J6AWNERYJBKBHAQO4BSJ6R7TDAQDIBDVCZCO`](https://stellar.expert/explorer/testnet/contract/CBU5SXP7X2GZ5UWYH7T4J6AWNERYJBKBHAQO4BSJ6R7TDAQDIBDVCZCO) |
| DeFindex vault (Blend strategy) | [`CBFWUEDYOKYNCHR6VX7CCK3RNDQZA7GKAXDURFR6RQPPTVAK37HADZUA`](https://stellar.expert/explorer/testnet/contract/CBFWUEDYOKYNCHR6VX7CCK3RNDQZA7GKAXDURFR6RQPPTVAK37HADZUA) |
| test USDC for azalea-earn-admin | [`d5b185ed8263…`](https://stellar.expert/explorer/testnet/tx/d5b185ed8263285760e10113929bcb34f6b1e8f1418e2e7be00d063d487f0eff) |
| test USDC for azalea-earn-user | [`288dbfb18846…`](https://stellar.expert/explorer/testnet/tx/288dbfb1884671e69c66982f1abefa5231c061a3b0e2947935f466f0e9afe5ad) |
| create vault | [`1813f0450b13…`](https://stellar.expert/explorer/testnet/tx/1813f0450b131af532b25e67b3d8714aef2bebcbf23380ed3a55006c020d9a62) |
| first vault deposit | [`722c19b596fe…`](https://stellar.expert/explorer/testnet/tx/722c19b596feb717fb00e2276019f62567dbce8ffb0b2a46be74c91ec08a80b6) |
| lend the first deposit | [`7a0442b1e697…`](https://stellar.expert/explorer/testnet/tx/7a0442b1e6976751671b09c7c9b31e1164af16e68bfab21a6274386894b684d2) |
| deploy AzaleaEarn | [`2b57099cb015…`](https://stellar.expert/explorer/testnet/tx/2b57099cb015cc1b3f2155188f652d9afb9f68bdd61dd97c25846c61f36bfbd6) |
| deploy AzaleaEarn | [`f5ac7c3f5907…`](https://stellar.expert/explorer/testnet/tx/f5ac7c3f59078ed49e046423997f9d462bfbcee3e043eb3535daa0f6a2701f0d) |
| accept the vault for USDC | [`76bdb70d857f…`](https://stellar.expert/explorer/testnet/tx/76bdb70d857f2366c62953b8c385f635155e339e4ec57b92e2a58ee64baef9f7) |
| demo: create plan | [`febc78b18661…`](https://stellar.expert/explorer/testnet/tx/febc78b1866172418b1b71b656c6c6bba7e1b8493c4d4b9f869b8dd5ea44ae07) |
| plan 0: order 1 | [`926af50afac0…`](https://stellar.expert/explorer/testnet/tx/926af50afac026a27b230e1785218cc480b11a0a629c513959ddb637d6b0fc1f) |
| plan 0: order 2 | [`f3bd2914092c…`](https://stellar.expert/explorer/testnet/tx/f3bd2914092c3ccd83d861e719c8750123f5145c9d148c35126c0733868e4542) |
| demo: stop plan | [`c3e90405e344…`](https://stellar.expert/explorer/testnet/tx/c3e90405e344432296959890e59cd356435d0f7c689768682254202e1fde8491) |
<!-- deployment:end -->

## What existed before and what is new

[Azalea](https://azalea-finance.xyz) is a live DCA product. This repository holds only the work done for the hackathon.

| Before 14 December 2026 (not submitted) | New, in this repository |
| --- | --- |
| The Azalea site, backend and Hyperliquid product | Nothing from them is included |
| The v1 `DcaManager` contract, on mainnet since October 2026: [`CBOZ…NZLW`](https://stellar.expert/explorer/public/contract/CBOZIS2FLQXJZH2NC5UKLOFZ4KYGOX2X6Y7OELEKQLKWXCGAJJCCNZLW). The budget waits in the contract and earns nothing | A new contract, `AzaleaEarn`. It doesn't touch v1 or its funds |
| Fixed order size and a minimum amount for each swap | Lending through DeFindex and Blend, orders that include interest, a minimum price per unit |
| One way to stop: withdraw the budget | A second way out, in vault shares, when the lending pool has no cash |
| | Events for every step, a demo page, tests with mock contracts, a deployment script and a testnet keeper |

Reused from Azalea: its logo, colours and typefaces on the demo page, and from v1 the two Soroswap calls in [`swap.rs`](contracts/dca_earn/src/swap.rs), the general flow (create, execute, withdraw) and the 0.1% creation fee.

## How it works

```mermaid
sequenceDiagram
    participant U as User
    participant D as AzaleaEarn
    participant V as DeFindex vault (Blend)
    participant S as Soroswap
    U->>D: create_strategy (whole budget)
    D->>V: lend everything except the first order
    loop Every interval, called by the keeper
        D->>V: redeem 1 / (orders left) of the shares
        V-->>D: order amount + interest
        D->>S: swap, with a minimum price
        S-->>U: bought asset
    end
    U->>D: withdraw_remaining, at any time
    V-->>U: unspent budget + interest
```

Each order redeems an equal part of the shares the plan has left. No price feed is needed to share out the interest, and the last order empties the position.

If the vault or the swap fails, the whole transaction is cancelled: the money stays lent and the keeper tries again later.

### Details from the DeFindex code that shaped the contract

- **It measures balances instead of trusting return values.** The first deposit in an empty vault reports 1,000 more shares than it gives, and withdrawals through the Blend strategy round down below the amount reported. The contract holds the budgets of many plans, so a wrong number would let one plan spend another's money.
- **A new vault doesn't lend.** It keeps its first deposit idle and copies that split for later ones. The deployment script makes the first deposit and lends it.
- **A lending pool can run out of cash.** `withdraw_in_shares` gives the vault shares to the owner, who can redeem them later without this contract.

## Contract

| Function | Who | What it does |
| --- | --- | --- |
| `create_strategy` | user | Takes the budget and the fee, lends the part that waits |
| `withdraw_remaining` | plan owner | Stops the plan and returns the budget and interest |
| `withdraw_in_shares` | plan owner | Stops the plan and hands over the vault shares |
| `execute_order` | keeper | Runs one due order |
| `prepare_order` | keeper | Only takes the order out of the vault, if one transaction is too small for both steps |
| `current_value` | anyone | What the owner would get back now |
| `get_strategy`, `get_strategies`, `ids_of`, `next_id` | anyone | Read plans |
| `set_vault`, `set_keeper`, `set_treasury`, `set_fee_bps`, `transfer_admin` | admin | Settings. The fee is capped at 1% and applies to new plans |

Every step publishes a typed event (`created`, `prepared`, `order`, `stopped`, `left_in_shares`), which the page uses to link each order to its transaction.

Lending is a choice for each plan. The vault address is part of what the user signs, and it never changes for an existing plan.

## Risks and limits

- **Not audited.** Use it on testnet only.
- **The keeper sets the minimum price.** Someone who steals its key could run due orders at a bad price. They couldn't withdraw a budget or send it elsewhere. On testnet the keeper reads the price from the Soroswap pool, because test tokens have no market. On mainnet it needs an independent price.
- **Lending adds risk.** A loss in Blend or a bug in DeFindex would reduce the waiting budget. If the pool has no cash, orders wait.
- **The vault manager has power.** It can move the vault's funds between its strategies, and pause them. In this deployment the vault has one strategy and can't be upgraded.
- **What the tests don't prove.** They use mocks of the router and the vault. The testnet transactions listed above are what exercises the real DeFindex, Blend and Soroswap contracts.
- **The testnet interest rate says nothing about mainnet.**

## Before mainnet

An audit, an independent price source for the keeper, a price check inside the contract, and a decision on which Blend pool is safe enough for budgets that must stay available.

## Credits and license

[MIT](LICENSE). The fonts, Jost and Zen Old Mincho, are under the SIL Open Font License. The Azalea name and logo are not covered by the MIT license.

Built with AI assistance (Claude).
