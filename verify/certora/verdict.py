"""Turns a prover log into one line. PROVEN needs the rule and its vacuity check."""
import re
import sys

rule, code, seconds, log = sys.argv[1], int(sys.argv[2]), sys.argv[3], open(sys.argv[4]).read()
seen = dict(
    (name, word)
    for word, name in re.findall(r"^(Verified|Violated|Timeout|Unknown|Error): (\S+)$", log, re.M)
)
asserts, reached = seen.get(f"{rule}-Assertions"), seen.get(f"{rule}-rule_not_vacuous_cvlr")
if code == 0 and asserts == reached == "Verified":
    verdict = "PROVEN"
elif asserts == "Violated":
    verdict = "VIOLATED"
elif reached == "Violated":
    verdict = "VACUOUS"
else:
    verdict = "NO ANSWER"
error = re.search(r"\[\d{4}\][^\n]*|Encountered exception.*?(?= while running)", log)
print(f"{verdict:10}{rule} {seconds}s", error[0] if verdict == "NO ANSWER" and error else "")
sys.exit(verdict != "PROVEN")
