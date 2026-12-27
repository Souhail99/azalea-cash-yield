"""Thin wrapper around the Stellar CLI. Testnet only.

Keys stay in the CLI's own key store: scripts here know identity names, never secret keys.
"""
from __future__ import annotations

import json
import os
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STATE_FILE = ROOT / "deployments" / "testnet.json"
EXPLORER = "https://stellar.expert/explorer/testnet"
PRICE_SCALE = 10**12
UNIT = 10**7  # all assets used here have 7 decimals

ADMIN, KEEPER, USER = "azalea-earn-admin", "azalea-earn-keeper", "azalea-earn-user"

# Public testnet deployments, from the repositories of each protocol:
# blend-capital/blend-utils, defindex-io/stellar-contracts and soroswap/core.
XLM = "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC"
USDC = "CAQCFVLOBK5GIULPNZRGATJJMIZL5BSP7X5YJVMGCPTUEPFM4AVSRCJU"  # Blend's test USDC, not Circle's
USDC_LINE = "USDC:GATALTGTWIOT6BUDBCZM3Q4OQ4BO2COLOAZ7IYSKPLC2PMSOPPGF5V56"
DEFINDEX_FACTORY = "CDSCWE4GLNBYYTES2OCYDFQA2LLY4RBIAX6ZI32VSUXD7GO6HRPO4A32"
BLEND_STRATEGY = "CALLOM5I7XLQPPOPQMYAHUWW4N7O3JKT42KQ4ASEEVBXDJQNJOALFSUY"
SOROSWAP_ROUTER = "CCJUD55AG6W5HAI5LRVNKAE5WDP5XGZBUDS5WNTIVDU7O264UZZE7BRD"

# Blend's own faucet: 1,000 test USDC, once per account.
FAUCET = "https://ewqw4hx7oa.execute-api.us-east-1.amazonaws.com/getAssets?userId="
CLI_MIN = 30

HISTORY = True  # save transaction hashes in STATE_FILE. The keeper turns it off: it runs for days.

HASH = re.compile(r"(?:Signing transaction: |Transaction hash is |/tx/)([0-9a-f]{64})")


class CliError(RuntimeError):
    """The CLI failed. `code` is the contract error number, when there is one."""

    def __init__(self, log: str):
        # The useful part comes after the last "error:", spread over several lines.
        text = " ".join(log[max(log.rfind("error:"), 0):].split())
        found = re.search(r"Error\(Contract, #(\d+)\)", log)
        self.code = int(found.group(1)) if found else None
        self.log = log
        super().__init__(text[:400] or "the Stellar CLI failed without a message")


def cli(*args: str, record: str | None = None, stdin: str | None = None) -> str:
    """Runs `stellar ...` and returns its output. `record` saves the transaction hash."""
    env = {**os.environ, "NO_COLOR": "1", "STELLAR_INCLUSION_FEE": "10000"}
    try:
        done = subprocess.run(["stellar", *args], capture_output=True, text=True, env=env, cwd=ROOT, timeout=300,
                              input=stdin)
    except FileNotFoundError:
        raise SystemExit("The Stellar CLI is missing: https://developers.stellar.org/docs/tools/cli")
    except subprocess.TimeoutExpired:
        raise CliError("error: no answer from the network after 5 minutes. The transaction may still go through.")
    if done.returncode != 0:
        raise CliError(done.stderr or done.stdout)
    if record:
        for tx in dict.fromkeys(HASH.findall(done.stderr)):
            add_transaction(record, tx)
    return done.stdout.strip()


def invoke(contract: str, source: str, fn: str, record: str | None = None, **params):
    """Sends a transaction and returns the value of the contract function."""
    return _call(contract, source, fn, ["--send=yes"], record or fn, params)


def view(contract: str, fn: str, source: str = ADMIN, **params):
    """Reads a value. Nothing is signed or sent."""
    return _call(contract, source, fn, ["--send=no"], None, params)


def _call(contract, source, fn, flags, record, params):
    args = ["contract", "invoke", "--id", contract, "--source-account", source, "--network", "testnet", *flags, "--", fn]
    for name, value in params.items():
        if value is None:
            continue  # an Option left out is None for the contract
        if isinstance(value, bool):
            value = str(value).lower()
        args += [f"--{name}", value if isinstance(value, str) else json.dumps(value)]
    out = cli(*args, record=record)
    return json.loads(out) if out else None


def address(identity: str) -> str | None:
    try:
        return cli("keys", "address", identity)
    except CliError:
        return None


def load_state() -> dict:
    return json.loads(STATE_FILE.read_text()) if STATE_FILE.exists() else {}


def save_state(state: dict) -> None:
    STATE_FILE.parent.mkdir(exist_ok=True)
    STATE_FILE.write_text(json.dumps(state, indent=2) + "\n")


def add_transaction(step: str, tx: str) -> None:
    if HISTORY:
        state = load_state()
        log = state.setdefault("transactions", [])
        if all(entry["hash"] != tx for entry in log):
            log.append({"step": step, "hash": tx})
            save_state(state)
    print(f"  {step}: {EXPLORER}/tx/{tx}")


def balance(token: str, holder: str) -> int:
    return int(view(token, "balance", id=holder))


def quote(sell: str, buy: str, amount: int, source: str = ADMIN) -> int:
    """What Soroswap would pay for `amount` now."""
    return int(view(SOROSWAP_ROUTER, "router_get_amounts_out", source=source, amount_in=str(amount),
                    path=[sell, buy])[-1])


def fmt(units: int) -> str:
    return f"{units / UNIT:,.7f}"
