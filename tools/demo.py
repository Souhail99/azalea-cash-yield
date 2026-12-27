"""Full cycle on testnet, in about three minutes. Every step prints its transaction.

    python3 tools/demo.py             create a plan, run 2 orders, stop it
    python3 tools/demo.py --keep      same, but leave the plan running (start tools/keeper.py)
"""
from __future__ import annotations

import argparse
import json
import time

import keeper
from deploy import write_readme
from stellar_cli import ADMIN, UNIT, USDC, USER, XLM, address, balance, fmt, invoke, load_state, view

ORDER = 5 * UNIT
ORDERS = 4
INTERVAL = 60


def show(contract: str, plan: int) -> int:
    s = view(contract, "get_strategy", id=plan)
    value = int(view(contract, "current_value", id=plan))
    print(f"  orders {s['orders_done']}/{s['orders_total']}, waiting budget now worth {fmt(value)} USDC")
    return value


def run_one(contract: str, plan: int) -> None:
    """Runs the due order here, unless a keeper that is already running does it first."""
    done = int(view(contract, "get_strategy", id=plan)["orders_done"])
    keeper.tick(contract, only=plan)
    for _ in range(12):
        if int(view(contract, "get_strategy", id=plan)["orders_done"]) > done:
            return
        time.sleep(5)
    raise SystemExit("The order did not run. The reason is above. The plan is intact: run the demo again later.")


def main() -> None:
    parser = argparse.ArgumentParser(description="Runs one full plan on testnet.")
    parser.add_argument("--keep", action="store_true", help="leave the plan running")
    keep = parser.parse_args().keep
    state = load_state()
    if "dca_earn" not in state or address(ADMIN) != state["admin"]:
        raise SystemExit("This machine has no deployment of its own yet: run python3 tools/deploy.py")
    contract, vault, user = state["dca_earn"], state["vault"], state["user"]

    print(f"1. The user opens a plan: {ORDERS} orders of {fmt(ORDER)} USDC, one per minute, with lending on")
    plan = int(invoke(contract, USER, "create_strategy", record="demo: create plan", owner=user, sell_asset=USDC,
                      buy_asset=XLM, amount_per_order=str(ORDER), orders_total=ORDERS, interval_seconds=INTERVAL,
                      vault=json.dumps(vault)))
    show(contract, plan)

    print("2. First order: it was not lent, because it is due right away")
    run_one(contract, plan)
    lent = ORDER * (ORDERS - 1)
    show(contract, plan)

    print("3. One minute later, the rest has earned interest")
    time.sleep(INTERVAL + 10)
    value = show(contract, plan)
    print(f"  interest so far: {fmt(value - lent)} USDC")

    print("4. Second order: taken out of Blend, swapped on Soroswap and sent to the user, in one transaction")
    run_one(contract, plan)
    show(contract, plan)

    if keep:
        print(f"Plan {plan} keeps running. Start the keeper: python3 tools/keeper.py")
    else:
        print("5. The user stops the plan and gets the budget and the interest back")
        before = balance(USDC, user)
        invoke(contract, USER, "withdraw_remaining", record="demo: stop plan", id=plan)
        print(f"  received {fmt(balance(USDC, user) - before)} USDC")
    earned = int(view(contract, "get_strategy", id=plan)["yield_earned"])
    print(f"Interest realised by this plan: {fmt(earned)} USDC")
    write_readme()


if __name__ == "__main__":
    main()
