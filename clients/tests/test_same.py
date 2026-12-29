"""Both clients refuse the same transactions for the same reasons: the cases,
and thousands of random changes to the good ones."""
import base64, json, random, subprocess, unittest

from make_cases import change
from test_blackwall import CASES, HERE, verdict


def scramble(b64, rng):
    """One random change: to a byte, or to the list of steps."""
    kind = rng.randrange(4)
    if kind == 0:
        raw = bytearray(base64.b64decode(b64))
        for _ in range(rng.choice([1, 1, 2])):
            # Past the signatures, which the checks do not look at.
            raw[rng.randrange(60, len(raw))] = rng.randrange(256)
        return base64.b64encode(raw).decode()

    def edit(steps):
        step = rng.choice(steps)
        if kind == 1 and step[1]:
            step[1][rng.randrange(len(step[1]))] = rng.choice(rng.choice(steps)[1]
                                                             or step[1])
        elif kind == 2 and step[2]:
            data = bytearray(step[2])
            data[rng.randrange(len(data))] = rng.randrange(256)
            step[2] = bytes(data)
        else:
            i, j = rng.randrange(len(steps)), rng.randrange(len(steps))
            steps.insert(j, steps.pop(i) if rng.random() < .5 else list(steps[i]))
    return change(b64, edit)


class Same(unittest.TestCase):
    def test_both_say_the_same(self):
        cases = CASES["launches"] + CASES["claims"] + CASES["stakes"]
        good, rng = [c for c in cases if not c["refuse"]], random.Random(1)
        for _ in range(4000):
            case = dict(rng.choice(good))
            if "transactions" in case:
                txs = case["transactions"] = list(case["transactions"])
                i = rng.randrange(len(txs))
                txs[i] = scramble(txs[i], rng)
            else:
                case["transaction"] = scramble(case["transaction"], rng)
            cases.append(case)
        run = subprocess.run(["node", HERE / "verdicts.ts"], text=True, check=True,
                             input="".join(json.dumps(c) + "\n" for c in cases),
                             stdout=subprocess.PIPE)
        theirs = [json.loads(line) for line in run.stdout.splitlines()]
        self.assertEqual(len(theirs), len(cases))
        signed = 0
        for case, their in zip(cases, theirs):
            ours = verdict(case)
            signed += not ours
            self.assertEqual(ours, their, json.dumps(case))
        self.assertGreater(signed, len(good))  # some changes are harmless


if __name__ == "__main__":
    unittest.main()
