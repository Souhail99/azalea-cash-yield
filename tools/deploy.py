"""Deploys everything on testnet: test accounts, a DeFindex vault that lends on Blend, and AzaleaEarn.

    python3 tools/deploy.py

Safe to run again: finished steps are read from deployments/testnet.json and skipped.
"""
from __future__ import annotations

import hashlib
import json
import re
import subprocess
import time
import urllib.request

from stellar_cli import (
    ADMIN, BLEND_STRATEGY, CLI_MIN, DEFINDEX_FACTORY, EXPLORER, FAUCET, KEEPER, ROOT, SOROSWAP_ROUTER, UNIT, USDC, USDC_LINE, USER, XLM,
    CliError, address, balance, cli, fmt, invoke, load_state, quote, save_state, view,
)

FEE_BPS = 10  # 0.1% of the budget, once, like the v1 contract
VAULT_FEE_BPS = 0  # all the interest goes to users
VAULT_SEED = 20 * UNIT  # first deposit of the vault, made by us so that no user pays for it
XLM_TO_SPEND = {ADMIN: 500 * UNIT, USER: 1_000 * UNIT}  # test XLM swapped for Blend's test USDC


def check_tools() -> None:
    """Old versions fail late, with messages that don't name the cause."""
    found = re.search(r"(\d+)\.", cli("--version"))
    if not found or int(found[1]) < CLI_MIN:
        raise SystemExit(f"The Stellar CLI must be version {CLI_MIN} or later. Update it, then run this again.")
    try:
        rust = subprocess.run(["rustc", "--version"], capture_output=True, text=True).stdout
    except FileNotFoundError:
        raise SystemExit("Rust is missing: https://www.rust-lang.org/tools/install")
    version = re.search(r"(\d+)\.(\d+)", rust)
    if version and (int(version[1]), int(version[2])) < (1, 91):
        raise SystemExit("soroban-sdk 30 needs Rust 1.91 or later: run `rustup update stable`, then run this again.")


def step(text: str) -> None:
    print(f"\n{text}")


def remember(**values) -> None:
    state = load_state()
    state.update(values)
    save_state(state)


def accounts() -> dict[str, str]:
    step("1. Test accounts")
    found = {}
    for name in (ADMIN, KEEPER, USER):
        if not address(name):
            cli("keys", "generate", name, "--network", "testnet", "--fund")
        found[name] = address(name)
        print(f"  {name}: {found[name]}")
    return found


def faucet(name: str, holder: str) -> None:
    """1,000 test USDC from Blend. Its answer is a transaction that we have to sign as well."""
    with urllib.request.urlopen(FAUCET + holder, timeout=20) as answer:
        envelope = answer.read().decode().strip().strip('"')
    # Someone else wrote it. Sign it only if all it does is open trustlines and pay this account.
    tx = json.loads(cli("tx", "decode", stdin=envelope))["tx"]["tx"]
    for operation in tx["operations"]:
        body = operation["body"]
        if "change_trust" not in body and body.get("payment", {}).get("destination") != holder:
            raise ValueError("the faucet sent an unexpected transaction")
    signed = cli("tx", "sign", "--sign-with-key", name, "--network", "testnet", stdin=envelope)
    cli("tx", "send", "--network", "testnet", stdin=signed, record=f"test USDC for {name}")


def test_usdc(name: str, holder: str, needed: int) -> None:
    """Blend's pool only lends its own test USDC: from Blend's faucet, or bought on Soroswap with test XLM."""
    def held() -> int | None:
        try:
            return balance(USDC, holder)
        except CliError:  # no trustline yet
            return None

    if (held() or 0) >= needed:
        return
    try:
        faucet(name, holder)
    except (CliError, OSError, ValueError, KeyError, TypeError) as error:
        print(f"  the faucet didn't work ({error}), so {name} buys test USDC on Soroswap")
    if (held() or 0) >= needed:
        print(f"  {name} holds {fmt(held())} test USDC")
        return
    if held() is None:
        cli("tx", "new", "change-trust", "--source-account", name, "--network", "testnet", "--line", USDC_LINE,
            record=f"trustline {name}")
    spend = XLM_TO_SPEND[name]
    expected = quote(XLM, USDC, spend)
    if expected < needed:
        raise SystemExit(
            f"Soroswap pays only {fmt(expected)} test USDC for {fmt(spend)} XLM, and {name} needs {fmt(needed)}.\n"
            f"Raise XLM_TO_SPEND, or use the faucet of https://testnet.blend.capital for {holder}."
        )
    invoke(SOROSWAP_ROUTER, name, "swap_exact_tokens_for_tokens", record=f"buy test USDC {name}",
           amount_in=str(spend), amount_out_min=str(expected * 95 // 100), path=[XLM, USDC], to=holder,
           deadline=str(int(time.time()) + 600))
    print(f"  {name} holds {fmt(balance(USDC, holder))} test USDC")


def vault(admin: str) -> str:
    step("3. DeFindex vault that lends on Blend")
    contract = load_state().get("vault")
    if not contract:
        # Roles: 0 emergency manager, 1 fee receiver, 2 manager, 3 rebalance manager.
        # Keep the name short: a long one makes the vault's constructor fail.
        contract = invoke(
            DEFINDEX_FACTORY, ADMIN, "create_defindex_vault", record="create vault",
            roles={str(role): admin for role in range(4)}, vault_fee=VAULT_FEE_BPS,
            assets=[{"address": USDC, "strategies": [
                {"address": BLEND_STRATEGY, "name": "USDC Blend Strategy", "paused": False}]}],
            soroswap_router=SOROSWAP_ROUTER, name_symbol={"name": "Azalea USDC", "symbol": "azUSDC"}, upgradable=False)
        remember(vault=contract)
    print(f"  vault {contract}")

    if int(view(contract, "total_supply")) == 0:
        invoke(contract, ADMIN, "deposit", record="first vault deposit", amounts_desired=[str(VAULT_SEED)],
               amounts_min=[str(VAULT_SEED)], **{"from": admin}, invest=True)
    # A new vault keeps its first deposit idle, even with invest on, and copies that split for the
    # next deposits. Without this step the users' money would never be lent.
    funds = view(contract, "fetch_total_managed_funds")[0]
    if int(funds["invested_amount"]) == 0:
        invoke(contract, ADMIN, "rebalance", record="lend the first deposit", caller=admin,
               instructions=[{"Invest": [BLEND_STRATEGY, str(funds["idle_amount"])]}])
        funds = view(contract, "fetch_total_managed_funds")[0]
    print(f"  lent on Blend: {fmt(int(funds['invested_amount']))} test USDC")
    return contract


def dca_earn(found: dict[str, str], vault_id: str) -> str:
    step("4. AzaleaEarn contract")
    contract = load_state().get("dca_earn")
    if not contract:
        cli("contract", "build")
        builds = sorted(ROOT.glob("target/wasm32*/release/dca_earn.wasm"), key=lambda p: p.stat().st_mtime)
        if not builds:
            raise SystemExit("`stellar contract build` left no dca_earn.wasm in target/")
        out = cli("contract", "deploy", "--wasm", str(builds[-1]), "--source-account", ADMIN, "--network", "testnet",
                  "--", "--admin", found[ADMIN], "--keeper", found[KEEPER], "--treasury", found[ADMIN],
                  "--router", SOROSWAP_ROUTER, "--fee_bps", str(FEE_BPS), record="deploy AzaleaEarn")
        contract = re.findall(r"C[A-Z2-7]{55}", out)[-1]
        remember(dca_earn=contract, wasm_sha256=hashlib.sha256(builds[-1].read_bytes()).hexdigest())
    print(f"  AzaleaEarn {contract}")
    if view(contract, "get_vault", asset=USDC) != vault_id:
        invoke(contract, ADMIN, "set_vault", record="accept the vault for USDC", asset=USDC, vault=json.dumps(vault_id))
    return contract


def write_readme() -> None:
    """Fills the deployment table of the README from deployments/testnet.json."""
    state, readme = load_state(), ROOT / "README.md"
    rows = ["| What | Testnet |", "| --- | --- |"]
    for label, key in (("AzaleaEarn contract", "dca_earn"), ("DeFindex vault (Blend strategy)", "vault")):
        rows.append(f"| {label} | [`{state[key]}`]({EXPLORER}/contract/{state[key]}) |")
    rows += [f"| {tx['step']} | [`{tx['hash'][:12]}…`]({EXPLORER}/tx/{tx['hash']}) |" for tx in state.get("transactions", [])]
    start, end = "<!-- deployment:start -->", "<!-- deployment:end -->"
    text = readme.read_text()
    head, rest = text.split(start)
    readme.write_text(head + start + "\n" + "\n".join(rows) + "\n" + end + rest.split(end)[1])


def write_page_config() -> None:
    """Public addresses only: the page has no server and no key."""
    state = load_state()
    config = {"admin": state["admin"], "dcaEarn": state["dca_earn"], "vault": state["vault"], "router": SOROSWAP_ROUTER,
              "usdc": USDC, "xlm": XLM, "usdcLine": USDC_LINE, "feeBps": FEE_BPS}
    (ROOT / "web" / "deployment.js").write_text(
        "// Written by tools/deploy.py. Public addresses only.\nexport default " + json.dumps(config, indent=2) + ";\n")


def main() -> None:
    check_tools()
    found = accounts()
    if load_state().get("admin", found[ADMIN]) != found[ADMIN]:
        print("  The recorded deployment belongs to someone else. This makes your own.")
        save_state({})
    remember(network="testnet", admin=found[ADMIN], keeper=found[KEEPER], user=found[USER])
    step("2. Test USDC")
    test_usdc(ADMIN, found[ADMIN], VAULT_SEED)
    test_usdc(USER, found[USER], 25 * UNIT)
    vault_id = vault(found[ADMIN])
    dca_earn(found, vault_id)
    write_readme()
    write_page_config()
    print("\nDone. Addresses are in deployments/testnet.json, README.md and web/deployment.js.")
    print("Next: python3 tools/demo.py for a full cycle here, or python3 tools/start.py for the page.")


if __name__ == "__main__":
    main()
