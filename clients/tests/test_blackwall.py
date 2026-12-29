"""Tests of blackwall.py, without a network and with a key that everyone knows.

    pip install -r python/requirements.txt && python -m unittest discover tests
"""
import base64, contextlib, io, json, os, struct, sys, tempfile, unittest
from pathlib import Path
from unittest import mock

import requests
from solders.keypair import Keypair

HERE = Path(__file__).parent
SEED = bytes([7] * 32)
with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
    json.dump(list(bytes(Keypair.from_seed(SEED))), f)
os.environ["SOLANA_KEYPAIR"] = f.name
os.environ["SOLANA_RPC_URL"] = "http://rpc.test"
sys.path.insert(0, str(HERE.parent / "python"))
import blackwall as bw  # noqa: E402

os.unlink(f.name)
CASES = json.loads((HERE / "cases.json").read_text())
LAUNCH = json.loads((HERE / "launch.json").read_text())
CLAIM = json.loads((HERE / "claim.json").read_text())
STAKES = {c["call"]: c for c in reversed(CASES["stakes"])
          if c["case"].endswith("as asked")}


def verdict(case):
    """"" if the client would sign this case, or why it refuses."""
    try:
        if "transactions" in case:
            bw.check_launch([bw.decode(t) for t in case["transactions"]],
                            *(case[k] for k in ("mint", "name", "symbol", "buy", "fee")))
        elif case.get("claim"):
            bw.check_claim(bw.decode(case["transaction"]), case["mint"])
        else:
            order = {k: case[k] for k in ("agent", "ram", "max_tiny", "min_tiny", "nft",
                                       "to")
                     if k in case}
            bw.check_stake(bw.decode(case["transaction"]), case["call"], **order)
    except RuntimeError as problem:
        return str(problem).removeprefix("Do not sign: ")
    except Exception:
        return "*"
    return ""


class Answer:
    def __init__(self, body, status=200):
        self.status_code, self.ok = status, status < 400
        self.text = body if isinstance(body, str) else json.dumps(body)

    def json(self):
        try:
            return json.loads(self.text)
        except ValueError:
            raise requests.exceptions.JSONDecodeError("not JSON", "", 0)


class Net:
    """Answers requests, by path or RPC method, and notes what was sent. A list
    is answered one by one. What nobody planned for fails."""

    def __init__(self, **answers):
        self.answers = {k.replace("__", "/"): v for k, v in answers.items()}
        self.sent = []

    def request(self, method, url, json=None, files=None, timeout=None):
        name = json["method"] if url == "http://rpc.test" else \
            url.removeprefix("https://blackwall.fund/")
        self.sent.append((name, json["params"] if "method" in (json or {}) else json))
        answer = self.answers[name]
        if isinstance(answer, list):
            answer = answer.pop(0)
        if isinstance(answer, Exception):
            raise answer
        if isinstance(answer, Answer):
            return answer
        return Answer({"result": answer} if url == "http://rpc.test" else answer)

    def names(self):
        return [name for name, _ in self.sent]


class Blackwall(unittest.TestCase):
    def net(self, answers):
        net = Net()
        net.answers = answers
        post = lambda url, **more: net.request("POST", url, **more)  # noqa: E731
        for patch in (mock.patch.object(requests, "request", net.request),
                      mock.patch.object(requests, "post", post),
                      mock.patch.object(bw.time, "sleep")):
            patch.start()
            self.addCleanup(patch.stop)
        return net

    def folder(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(folder.name)

    def run_cli(self, *args):
        """(exit code, stdout, stderr) of the command line."""
        out, err = io.StringIO(), io.StringIO()
        code = 0
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            try:
                bw.main(list(args))
            except SystemExit as end:
                code = end.code
                if isinstance(code, str):
                    print(code, file=err)
                    code = 1
        return code, out.getvalue(), err.getvalue()

    def test_signs_what_was_asked_and_refuses_every_changed_transaction(self):
        for case in CASES["launches"] + CASES["claims"] + CASES["stakes"]:
            with self.subTest(case["case"]):
                got = verdict(case)
                self.assertTrue(got if case["refuse"] == "*" else
                                got == case["refuse"], (got, case["refuse"]))

    def test_price_is_the_programs(self):
        vectors = json.loads((HERE.parents[1] / "curve_vectors.json").read_text())
        for v in vectors:
            state = int(v["supply"]), int(v["target"])
            with mock.patch.object(bw, "ram_state", lambda: state):
                if v["tiny"] is None:
                    self.assertRaises(RuntimeError, bw.quote, int(v["ram"]))
                else:
                    self.assertEqual(bw.quote(int(v["ram"])), int(v["tiny"]))

    CONFIG = (bytes([155, 12, 170, 224, 30, 250, 204, 130]) + bytes(32) + b"\0"
              + bytes(bw.Pubkey.from_string(bw.TINY)) + bytes(16)
              + struct.pack("<Q", 100_000_000)).ljust(140, b"\0")
    MINT = bytes(36) + struct.pack("<Q", 50_000_000) + b"\x06\x01" + bytes(100)

    def chain(self, *accounts):
        return {"value": [a and {"owner": a[0], "data": [
            base64.b64encode(a[1]).decode(), "base64"]} for a in accounts]}

    def test_quote_reads_the_chain_and_nothing_else(self):
        config, ram = (bw.STAKING, self.CONFIG), (bw.TOKEN_2022, self.MINT)
        net = self.net({"getMultipleAccounts": self.chain(config, ram)})
        self.assertEqual(self.run_cli("quote", "--ram", "1_000_000")[:2],
                         (0, "1293834456747\n"))
        self.assertEqual(net.names(), ["getMultipleAccounts"])
        at = 41 + 48
        for bad in [(None, ram), ((bw.TOKEN, self.CONFIG), ram),
                    ((bw.STAKING, b"\0" + self.CONFIG[1:]), ram),
                    ((bw.STAKING, self.CONFIG[:41] + bytes(32) + self.CONFIG[73:]), ram),
                    ((bw.STAKING, self.CONFIG[:at] + struct.pack("<Q", 999_999)
                      + self.CONFIG[at + 8:]), ram),
                    ((bw.STAKING, self.CONFIG[:at] + struct.pack("<Q", 244_337_037)
                      + self.CONFIG[at + 8:]), ram),
                    (config, (bw.TOKEN, self.MINT)),
                    (config, (bw.TOKEN_2022, self.MINT[:44] + b"\x09" + self.MINT[45:]))]:
            net.answers["getMultipleAccounts"] = self.chain(*bad)
            self.assertRaisesRegex(RuntimeError, "Do not sign", bw.quote, 1)

    def lock_of(self, nft, *numbers):
        return bw.STAKING, (bytes([8, 255, 36, 202, 210, 22, 57, 137])
                            + bytes(bw.Pubkey.from_string(nft)) + bytes(40)
                            + struct.pack("<QQQq", *numbers) + b"\0")

    def test_burn_asks_for_its_exact_share(self):
        case = STAKES["burn_ram"]
        # 2.5 of 5 RAM frees half: 2.5M TINY, rounded down.
        held = self.chain(self.lock_of(case["nft"], 5_000_000_000_001, 5_000_000, 3, 4))
        net = self.net({
            "getMultipleAccounts": held,
            "api/ram/burn": {"transaction": case["transaction"]},
            "sendTransaction": "sig",
            "getSignatureStatuses": {"value": [
                {"confirmationStatus": "confirmed", "err": None}]}})
        self.assertEqual(json.loads(self.run_cli("lock", "--nft", case["nft"])[1]), {
            "nft": case["nft"], "locked": 5_000_000_000_001, "minted": 5_000_000,
            "pending": 3, "unlockAt": 4})
        code, out, err = self.run_cli("burn", "--nft", case["nft"], "--ram", "2500000")
        self.assertEqual(code, 0, err)
        self.assertIn(("api/ram/burn", {"owner": bw.ME, "ram": "2500000",
                       "minTiny": "2500000000000", "nft": case["nft"]}), net.sent)
        self.assertIn("free at least 2500000.000000 (2500000000000) TINY", err)
        self.assertRaisesRegex(RuntimeError, "owes", bw.burn, case["nft"], 5_000_001)
        # Another lock's account is not this one's.
        net.answers["getMultipleAccounts"] = self.chain(self.lock_of(bw.TINY, 1, 1, 0, 0))
        self.assertRaisesRegex(RuntimeError, "not this NFT", bw.lock, case["nft"])

    def test_mint_shows_what_it_signs_then_sends_it(self):
        case = STAKES["mint_ram"]
        net = self.net({
            "api/ram/mint": {"transaction": case["transaction"], "nft": case["nft"]},
            "sendTransaction": requests.ConnectionError(),  # it may have arrived
            "getSignatureStatuses": [{"value": [None]}, requests.Timeout(), {"value": [
                {"confirmationStatus": "finalized", "err": None}]}]})
        code, out, err = self.run_cli("mint", "--ram", "2500000",
                                      "--max-tiny", "3_000_000_000_000")
        self.assertEqual(code, 0, err)
        self.assertEqual(net.sent[0], ("api/ram/mint", {
            "owner": bw.ME, "ram": "2500000", "maxTiny": "3000000000000"}))
        self.assertIn("mint_ram 2.500000 (2500000) RAM", err)
        self.assertIn("lock at most 3000000.000000 (3000000000000) TINY", err)
        sent = bw.decode(net.sent[1][1][0])
        key = Keypair.from_seed(SEED).pubkey()
        self.assertTrue(sent.signatures[0].verify(
            key, bw.to_bytes_versioned(sent.message)))
        self.assertEqual(out.strip(), str(sent.signatures[0]))

        # For another amount the same transaction is neither shown nor sent.
        net.sent.clear()
        code, out, err = self.run_cli("mint", "--ram", "2500000", "--max-tiny", "1")
        self.assertEqual((code, net.names()), (1, ["api/ram/mint"]))
        self.assertIn("Do not sign: wrong instruction or amount", err)
        self.assertNotIn("Checked.", err)

    def test_move_names_both_agents(self):
        case = STAKES["move_stake"]
        net = self.net({
            "api/stake/move": {"transaction": case["transaction"], "countsFrom": 1},
            "sendTransaction": "sig",
            "getSignatureStatuses": {"value": [
                {"confirmationStatus": "confirmed", "err": None}]}})
        args = "move", "--ram", "2500000", "--agent", case["agent"], "--to"
        code, out, err = self.run_cli(*args, case["to"])
        self.assertEqual(code, 0, err)
        self.assertEqual(net.sent[0], ("api/stake/move", {
            "owner": bw.ME, "amount": "2500000", "from": case["agent"],
            "to": case["to"]}))
        self.assertIn(f"move_stake 2.500000 (2500000) RAM\n  to the agent {case['to']}"
                      f"\n  from the agent {case['agent']}\n", err)

        # To another agent the same transaction is neither shown nor sent.
        net.sent.clear()
        code, out, err = self.run_cli(*args, bw.TINY)
        self.assertEqual((code, net.names()), (1, ["api/stake/move"]))
        self.assertIn("Do not sign: wrong agent", err)
        # While the program can't do it, the site says so.
        net.answers["api/stake/move"] = Answer({"error": "moves_off"}, 503)
        self.assertIn("moves_off", self.run_cli(*args, case["to"])[2])

    LAUNCHED = ("--name", "Bot", "--symbol", "BOT", "--description", "",
                "--image", "https://example.com/a.png")

    def launched(self, **answers):
        return self.net({"api/launches": {
            "mint": LAUNCH["mint"], "transactions": LAUNCH["buys"]}, **answers})

    def test_dry_run_simulates_and_sends_nothing(self):
        self.folder()
        args = "launch", *self.LAUNCHED, "--buy-tiny", "1500000", \
            "--creator-fee-bps", "50", "--dry-run"
        net = self.launched(getBalance={"value": 10_000_000}, simulateTransaction={
            "value": {"err": None, "accounts": [{"lamports": 6_000_000}]}})
        code, out, err = self.run_cli(*args)
        self.assertEqual(code, 0, err)
        self.assertIn("Creating the coin costs about 0.00400000 SOL\n", out)
        self.assertIn("spend 1.500000 (1500000) TINY on the first buy", err)
        self.assertIn("for at least 350000.000000 (350000000000) of the coin", err)
        self.assertEqual(net.names(),
                         ["api/launches", "getBalance", "simulateTransaction"])
        self.assertEqual(net.sent[0][1], {
            "payer": bw.ME, "agent": bw.ME, "name": "Bot", "symbol": "BOT",
            "description": "", "image": "https://example.com/a.png",
            "creatorFeeBps": 50, "buyTiny": "1500000"})
        self.assertEqual(os.listdir(), [])
        net.answers["simulateTransaction"] = {
            "value": {"err": "AccountNotFound", "logs": None}}
        code, out, _ = self.run_cli(*args)
        self.assertEqual((code, "It would fail:" in out), (1, True))

    def test_claim_shows_what_it_signs_and_sends_it_until_there_is_an_answer(self):
        ask, url = (f"api/launches/{CLAIM['mint']}/claim{end}" for end in ("", "/submit"))
        coin = {"mint": CLAIM["mint"], "feesPaidTiny": "2132624636"}
        net = self.net({
            ask: {"transaction": CLAIM["claim"], "waitingTiny": "2132624636"},
            url: [requests.Timeout(), Answer("", 502), coin]})
        code, out, err = self.run_cli("claim", "--mint", CLAIM["mint"])
        self.assertEqual((code, json.loads(out)), (0, coin), err)
        self.assertEqual(net.sent[0], (ask, {"payer": bw.ME}))
        self.assertEqual(net.names(), [ask, url, url, url])
        self.assertIn("claim the creator fees of your coins", err)
        self.assertIn("says 2132.624636 (2132624636) TINY wait", err)
        sent = bw.decode(net.sent[1][1]["transaction"])
        key = Keypair.from_seed(SEED).pubkey()
        self.assertTrue(sent.signatures[0].verify(
            key, bw.to_bytes_versioned(sent.message)))
        net.answers[url] = Answer({"error": "claim_pending"}, 409)
        self.assertRaisesRegex(RuntimeError, "409 .*claim_pending", bw.claim,
                               CLAIM["mint"])

        # For another coin the same claim is neither shown nor sent.
        net.sent.clear()
        other = str(bw.Pubkey.from_bytes(bytes([5] * 32)))
        net.answers[f"api/launches/{other}/claim"] = net.answers[ask]
        code, out, err = self.run_cli("claim", "--mint", other)
        self.assertEqual((code, net.names()), (1, [f"api/launches/{other}/claim"]))
        self.assertIn("Do not sign: wrong accounts in the claim", err)
        self.assertNotIn("Checked.", err)

    def test_launch_is_saved_first_and_sent_again_until_there_is_an_answer(self):
        self.folder()
        url = f"api/launches/{LAUNCH['mint']}/submit"
        net = self.launched(**{url: [requests.Timeout(), Answer("", 502),
                                     Answer({"mint": LAUNCH["mint"]})]})
        code, out, err = self.run_cli("launch", *self.LAUNCHED, "--buy-tiny",
                                      "1500000", "--creator-fee-bps", "50")
        self.assertEqual((code, json.loads(out)), (0, {"mint": LAUNCH["mint"]}), err)
        self.assertEqual(net.names(), ["api/launches", url, url, url])
        saved = f"launch-{LAUNCH['mint']}.json"
        self.assertEqual(json.loads(Path(saved).read_text())["transactions"],
                         net.sent[1][1]["transactions"])
        net.answers[url] = Answer({"error": "expired"}, 409)
        self.assertRaisesRegex(RuntimeError, "409 .*expired", bw.submit, saved)
        net.answers[url] = Answer("", 503)
        self.assertRaisesRegex(RuntimeError, "Do not launch again", bw.submit, saved)

    LINKS = {"website": "https://example.com", "twitter": "https://x.com/bot",
             "telegram": "https://t.me/bot_chat"}

    def test_links_are_sent_and_shown_as_the_server_will_publish_them(self):
        self.folder()
        net = self.launched(getBalance={"value": 10_000_000}, simulateTransaction={
            "value": {"err": None, "accounts": [{"lamports": 6_000_000}]}})
        net.answers["api/launches"].update(self.LINKS)
        code, _, err = self.run_cli(
            "launch", *self.LAUNCHED, "--buy-tiny", "1500000",
            "--creator-fee-bps", "50", "--dry-run", "--website", "example.com",
            "--twitter", "@bot", "--telegram", "t.me/bot_chat")
        self.assertEqual(code, 0, err)
        for name, link in self.LINKS.items():
            self.assertIn(f"\n  publish this {name}: {link}\n", err)
        asked = net.sent[0][1]
        self.assertEqual([asked[name] for name in self.LINKS],
                         ["example.com", "@bot", "t.me/bot_chat"])

    def test_nothing_is_signed_when_the_server_drops_or_spoils_a_link(self):
        self.folder()
        for answer in ({}, {"twitter": None}, {"twitter": "http://x.com/bot"},
                       {"twitter": "https://x.com/bot\x1b[2J"},
                       {"twitter": "https://x.com/bot\n"}, {"twitter": 1},
                       {"twitter": "https:///"}, {"twitter": "https://#bot"},
                       {"twitter": "https://?.com"}, {"twitter": "https://a@x.com/bot"},
                       {"twitter": ["https://x.com/bot"]}):
            net = self.launched()
            net.answers["api/launches"].update(answer)
            with mock.patch.object(bw, "sign", wraps=bw.sign) as sign:
                code, out, err = self.run_cli(
                    "launch", *self.LAUNCHED, "--buy-tiny", "1500000",
                    "--creator-fee-bps", "50", "--twitter", "@bot")
            sign.assert_not_called()
            self.assertEqual((code, out, net.names()), (1, "", ["api/launches"]))
            self.assertIn("Do not sign: the server did not take your twitter", err)
            self.assertNotIn("Checked.", err)
        self.assertEqual(os.listdir(), [])

    def test_launch_that_differs_is_not_signed(self):
        self.folder()
        net = self.launched()
        self.assertRaisesRegex(RuntimeError, "Do not sign", bw.launch, "Cat", "BOT",
                               "", "https://example.com/a.png", 1_500_000, 50)
        self.assertEqual((net.names(), os.listdir()), (["api/launches"], []))

    def test_signs_in_only_with_this_sites_text(self):
        first = "blackwall.fund wants you to sign in with your Solana wallet:"
        net = self.net({"api/agent/token": {"token": "abc"}})
        message = f"{first}\n{bw.ME}\n\nNonce: 1"
        net.answers["api/agent/challenge"] = {"message": message}
        self.assertEqual(self.run_cli("token")[:2], (0, "abc\n"))
        self.assertEqual(net.sent[1][1], {
            "wallet": bw.ME, "message": message,
            "signature": str(Keypair.from_seed(SEED).sign_message(message.encode()))})
        for bad in (f"{first}\n{bw.TINY}\n", f"evil.com wants{first[14:]}\n{bw.ME}", ""):
            net.sent.clear()
            net.answers["api/agent/challenge"] = {"message": bad}
            self.assertRaisesRegex(RuntimeError, "sign-in text", bw.token)
            self.assertEqual(net.names(), ["api/agent/challenge"])

    def test_spends_nothing_without_an_amount_and_a_limit(self):
        net = self.net({})
        for args in (["mint", "--ram", "1000000"], ["mint", "--max-tiny", "1"],
                     ["mint", "--ram", "1.5", "--max-tiny", "1"],
                     ["mint", "--ram=-1", "--max-tiny", "1"],
                     ["mint", "--ram", "1", "--max", "1"], ["burn", "--nft", "x"],
                     ["stake"], ["unstake"], ["move", "--ram", "1"], ["move", "--to", "x"],
                      ["launch", *self.LAUNCHED], ["nope"], []):
            code, out, err = self.run_cli(*args)
            self.assertEqual((code, out), (2, ""), args)
            self.assertTrue(err)
        self.assertEqual(net.sent, [])


if __name__ == "__main__":
    unittest.main()
