"""The program's source decides the addresses. Both clients must have the same."""
import json, re, unittest
from pathlib import Path

from solders.pubkey import Pubkey

ROOT = Path(__file__).parents[2]


def find(pattern, file):
    [found] = re.findall(pattern, (ROOT / file).read_text(), re.M)
    return found


class Addresses(unittest.TestCase):
    def test_both_clients_have_the_programs_addresses(self):
        program = find(r'^declare_id!\("(\w+)"\);', "program/src/lib.rs")
        seed = find(r'^pub const RAM_SEED: &\[u8\] = b"(.+)";', "program/src/constants.rs")
        ram, _ = Pubkey.find_program_address([seed.encode()], Pubkey.from_string(program))
        # The program takes any token when it is set up, so the deploy tool names TINY.
        tiny = find(r'^var tinyMint = \S+\("(\w+)"\)', "deploy/project.go")
        self.assertEqual(json.loads((ROOT / "idl/staking.json").read_text())["address"],
                         program)
        for file, start in (("python/blackwall.py", "^"),
                            ("ts/blackwall.ts", "^export const ")):
            for name, want in (("STAKING", program), ("RAM", str(ram)), ("TINY", tiny)):
                with self.subTest(file=file, name=name):
                    self.assertEqual(find(f'{start}{name} = "(.+)"', f"clients/{file}"),
                                     want)


if __name__ == "__main__":
    unittest.main()
