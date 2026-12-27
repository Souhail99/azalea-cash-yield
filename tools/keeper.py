"""Keeper: runs the orders that are due.

    python3 tools/keeper.py           every 5 seconds
    python3 tools/keeper.py --once    one pass

It signs with the CLI identity `azalea-earn-keeper`. That key can only run due orders and choose
their minimum price. It can't withdraw a budget or send it elsewhere.

TESTNET PRICE: the minimum comes from the Soroswap pool itself, because test tokens have no market
price. On mainnet it must come from an independent source, as the v1 keeper does: a quote from the
same pool can't detect a manipulated pool.
"""
from __future__ import annotations

import argparse
import time

import stellar_cli
from stellar_cli import KEEPER, PRICE_SCALE, CliError, address, fmt, invoke, load_state, quote, view

MAX_SLIPPAGE_BPS = 300
POLL_SECONDS = 5
PAGE = 20
RETRY_FIRST, RETRY_MAX = 30, 300

_retry: dict[int, tuple[int, float]] = {}  # plan -> (failures in a row, next try)


def min_price(sell: str, buy: str, amount: int) -> int:
    """Lowest accepted price: units bought per unit sold, times PRICE_SCALE."""
    out = quote(sell, buy, amount, source=KEEPER)
    return out * PRICE_SCALE * (10_000 - MAX_SLIPPAGE_BPS) // (amount * 10_000)


def due(contract: str, now: float) -> list[tuple[int, dict]]:
    plans, start = [], 0
    total = int(view(contract, "next_id", source=KEEPER))
    while start < total:
        for id_, plan in view(contract, "get_strategies", source=KEEPER, start=start, limit=PAGE):
            if plan["active"] and int(plan["next_order_at"]) <= now:
                plans.append((int(id_), plan))
        start += PAGE
    return plans


def too_heavy(error: CliError) -> bool:
    """The network limits what one transaction can compute, read and write."""
    text = error.log.lower()
    return error.code is None and any(w in text for w in ("exceededlimit", "exceeded limit", "resourcelimitexceeded", "txsorobaninvalid"))


def run_order(contract: str, id_: int, plan: dict) -> int:
    price = min_price(plan["sell_asset"], plan["buy_asset"], int(plan["amount_per_order"]))
    try:
        out = invoke(contract, KEEPER, "execute_order", record=f"plan {id_}: order {int(plan['orders_done']) + 1}",
                     id=id_, min_price=str(price))
    except CliError as error:
        if not (too_heavy(error) and int(plan["shares"]) > 0 and int(plan["idle"]) == 0):
            raise
        # Same work in two transactions: take the money out of the vault, then swap it.
        invoke(contract, KEEPER, "prepare_order", record=f"plan {id_}: take out order", id=id_)
        out = invoke(contract, KEEPER, "execute_order", record=f"plan {id_}: order {int(plan['orders_done']) + 1}",
                     id=id_, min_price=str(price))
    return int(out)


def tick(contract: str, now: float | None = None, only: int | None = None) -> int:
    """One pass over the due plans, or over the plan `only`. Returns the number of orders that ran."""
    now = time.time() if now is None else now
    ran = 0
    for id_, plan in due(contract, now):
        failures, not_before = _retry.get(id_, (0, 0.0))
        if now < not_before or (only is not None and id_ != only):
            continue
        try:
            out = run_order(contract, id_, plan)
        except (CliError, ValueError) as error:  # one bad plan must not stop the others
            wait = min(RETRY_FIRST * 2**failures, RETRY_MAX)
            _retry[id_] = (failures + 1, now + wait)
            print(f"plan {id_}: order not run, its budget is untouched. Next try in {wait} s. Reason: {error}", flush=True)
            continue
        _retry.pop(id_, None)
        ran += 1
        print(f"plan {id_}: order {int(plan['orders_done']) + 1}/{plan['orders_total']} bought {fmt(out)}", flush=True)
    return ran


def main() -> None:
    parser = argparse.ArgumentParser(description="Runs the due orders of AzaleaEarn on testnet.")
    parser.add_argument("--once", action="store_true", help="one pass, then stop")
    once = parser.parse_args().once
    state = load_state()
    if "dca_earn" not in state:
        raise SystemExit("No deployment yet: run python3 tools/deploy.py")
    if address(KEEPER) != state["keeper"]:
        raise SystemExit(f"This machine doesn't hold the key of the keeper {state['keeper']}.")
    run(state["dca_earn"], once)


def run(contract: str, once: bool = False) -> None:
    stellar_cli.HISTORY = False
    print(f"keeper of {contract}", flush=True)
    while True:
        try:
            tick(contract)
        except CliError as error:  # RPC down: keep going
            print(f"read failed: {error}", flush=True)
        if once:
            return
        time.sleep(POLL_SECONDS)


if __name__ == "__main__":
    main()
