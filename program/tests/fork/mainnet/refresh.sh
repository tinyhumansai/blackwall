#!/bin/bash
# Saves what the fork test needs from mainnet: the real TINY mint, and the Token-2022
# program as it is deployed now. Only reads public accounts.
set -euo pipefail
cd "$(dirname "$0")"
python3 - "${RPC_URL:-https://api.mainnet-beta.solana.com}" << 'END'
import base64
import hashlib
import json
import subprocess
import sys


def account(key):
    ask = {"jsonrpc": "2.0", "id": 1, "method": "getAccountInfo", "params": [key, {"encoding": "base64"}]}
    out = subprocess.run(
        ["curl", "-fsS", "--compressed", "--retry", "4", "--retry-all-errors", sys.argv[1],
         "-H", "content-type: application/json", "-d", json.dumps(ask)],
        check=True, capture_output=True,
    )
    result = json.loads(out.stdout)["result"]
    return result["context"]["slot"], base64.b64decode(result["value"]["data"][0])


mint = "2AF7CqwieUjUPALL7icuZtL3X7wENdjUjGBMmfV2pump"
mint_slot, mint_data = account(mint)
# Where the loader keeps the code of TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb.
slot, data = account("DoU57AYuPFu2QU514RktNPG22QhApEjnKxnBcu4BHDTY")
# The file ends with its section headers. What follows is room to grow.
code = data[45:]
start, size, count = (int.from_bytes(code[a:b], "little") for a, b in [(40, 48), (58, 60), (60, 62)])
code = code[: start + size * count]

open("tiny_mint.bin", "wb").write(mint_data)
open("token_2022.so", "wb").write(code)
info = {
    "tiny_mint": {"address": mint, "slot": mint_slot},
    "token_2022": {
        "slot": slot,
        "deployed_slot": int.from_bytes(data[4:12], "little"),
        "upgradeable": data[12] == 1,
        "sha256": hashlib.sha256(code).hexdigest(),
    },
}
open("state.json", "w").write(json.dumps(info, indent=2) + "\n")
print(json.dumps(info, indent=2))
END
