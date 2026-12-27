"""python3 -m unittest discover tools"""
import unittest
from unittest import mock

import keeper
from stellar_cli import HASH, PRICE_SCALE, CliError


def plan(**changes):
    return {"active": True, "next_order_at": 100, "sell_asset": "A", "buy_asset": "B", "amount_per_order": "50000000",
            "orders_done": 1, "orders_total": 4, "shares": "9", "idle": "0", **changes}


class KeeperTest(unittest.TestCase):
    def setUp(self):
        keeper._retry.clear()
        self.plans = {0: plan(), 1: plan(active=False), 2: plan(next_order_at=101), 3: plan()}
        self.sent = []
        self.fail = {}
        patches = [
            mock.patch.object(keeper, "view", self.view),
            mock.patch.object(keeper, "invoke", self.invoke),
            mock.patch.object(keeper, "quote", lambda sell, buy, amount, source: amount * 9),
            mock.patch("builtins.print"),
        ]
        for p in patches:
            p.start()
            self.addCleanup(p.stop)

    def view(self, _contract, fn, start=0, limit=0, **_):
        if fn == "next_id":
            return len(self.plans)
        return [[i, p] for i, p in self.plans.items() if start <= i < start + limit]

    def invoke(self, _contract, _source, fn, record=None, id=None, **params):
        self.sent.append((fn, id))
        self.price = params.get("min_price")
        errors = self.fail.get((fn, id), [])
        if errors:
            raise CliError(errors.pop(0))
        return "450000000"

    def test_runs_only_what_is_due(self):
        self.assertEqual(keeper.tick("C", now=100), 2)
        self.assertEqual(self.sent, [("execute_order", 0), ("execute_order", 3)])
        self.assertEqual(int(self.price), 9 * PRICE_SCALE * 97 // 100)

    def test_reads_every_page(self):
        self.plans = {i: plan() for i in range(45)}
        self.assertEqual(keeper.tick("C", now=100), 45)

    def test_a_failing_plan_waits_and_does_not_stop_the_others(self):
        self.fail[("execute_order", 0)] = ["error: HostError: Error(Contract, #1207)"] * 2
        self.assertEqual(keeper.tick("C", now=100), 1)
        self.sent.clear()
        keeper.tick("C", now=110)
        self.assertNotIn(("execute_order", 0), self.sent)  # too early to retry
        keeper.tick("C", now=131)
        self.assertIn(("execute_order", 0), self.sent)
        self.assertEqual(keeper._retry[0], (2, 131 + 60))
        keeper.tick("C", now=200)
        self.assertNotIn(0, keeper._retry)

    def test_a_heavy_order_is_split_in_two(self):
        self.fail[("execute_order", 0)] = ["error: HostError: Error(Budget, ExceededLimit)"]
        self.assertEqual(keeper.tick("C", now=100, only=0), 1)
        self.assertEqual(self.sent, [("execute_order", 0), ("prepare_order", 0), ("execute_order", 0)])

    def test_reads_the_transaction_hash_from_the_cli_log(self):
        log = "ℹ️ Signing transaction: " + "ab" * 32 + "\n🔗 https://stellar.expert/explorer/testnet/tx/" + "ab" * 32
        self.assertEqual(set(HASH.findall(log)), {"ab" * 32})


if __name__ == "__main__":
    unittest.main()
