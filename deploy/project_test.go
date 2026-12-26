package main

import (
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"

	"github.com/gagliardetto/solana-go"
)

const (
	testProgram = "BLACKXmWPxZR4pj3Rr7sj7ingdpTTsm3xpELzX2RadwY"
	testSeed    = "ram-1DKm29G11"
	testMint    = "BLKZ7mAXfXZ8MPwejngAPgDLrAsdDWCKqt93JTFRRRAM"
)

// folder makes a git repository with these files in it.
func folder(t *testing.T, files map[string]string) string {
	t.Helper()
	dir := t.TempDir()
	for name, text := range files {
		p := filepath.Join(dir, name)
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, args := range [][]string{{"init", "-q"}, {"add", "."}} {
		if out, err := exec.Command("git", append([]string{"-C", dir}, args...)...).CombinedOutput(); err != nil {
			t.Fatalf("%v: %s", err, out)
		}
	}
	return dir
}

// source is a contracts folder with the test's ids.
func source() map[string]string {
	return map[string]string{
		"program/src/lib.rs": `declare_id!("` + testProgram + `");`,
		"program/src/constants.rs": `/// It is ` + testMint + `.
pub const RAM_SEED: &[u8] = b"` + testSeed + `";
pub const RAM_NAME: &str = "RAM";
pub const RAM_URI: &str = "https://blackwall.fund/ram.json";
pub const LOCK_COLLECTION_NAME: &str = "RAM Locks";
pub const LOCK_COLLECTION_URI: &str = "https://blackwall.fund/locks.json";
`,
		"Anchor.toml":        `staking = "` + testProgram + `"`,
		"idl/staking.json":   `{"address": "` + testProgram + `"}`,
		"README.md":          testProgram + " " + testMint,
		"program/Cargo.toml": "[package]\nname = \"staking\"\n\n[lib]\ncrate-type = [\"cdylib\", \"lib\"]\nname = \"staking\"\n\n[features]\ndefault = []\n",
	}
}

func app() map[string]string {
	return map[string]string{
		"a/chain.go":     `"` + testProgram + `", "` + testSeed + `"`,
		"b/addresses.ts": `"` + testProgram + `" "` + testMint + `" "` + testSeed + `"`,
		"docs.md":        "Nothing.",
	}
}

func TestTheIdsComeFromTheSource(t *testing.T) {
	p, err := readProject(folder(t, source()))
	if err != nil {
		t.Fatal(err)
	}
	if p.program.String() != testProgram || p.ramSeed != testSeed || p.ramMint.String() != testMint {
		t.Errorf("%+v", p)
	}
	if p.ramURI != "https://blackwall.fund/ram.json" || p.locksURI != "https://blackwall.fund/locks.json" {
		t.Errorf("%+v", p)
	}
}

// Another repository that this one is checked against, with one thing wrong at a time.
func TestAnIdThatDiffersAnywhereIsFound(t *testing.T) {
	const otherProgram = "BLACKmTa7b9TGpsyDXx9kUuCEP5h6kWrtc7rXDzHqXvQ"
	const oldSeed, unlike = "ram-1AAAAAAAA", "7Np41oeYqPefeNQEHSv1UDhYrehxin3NStELsSKCT4K2"
	check := func(repo, app map[string]string, old ...solana.PublicKey) error {
		dir := folder(t, repo)
		p, err := readProject(dir)
		if err != nil {
			t.Fatal(err)
		}
		return p.checkIds(dir, folder(t, app), old...)
	}
	if err := check(source(), app()); err != nil {
		t.Fatal(err)
	}
	for name, change := range map[string]func(repo, app map[string]string){
		"another program in Go":    func(_, a map[string]string) { a["a/chain.go"] += otherProgram },
		"another program in docs":  func(_, a map[string]string) { a["docs.md"] += otherProgram },
		"another seed":             func(_, a map[string]string) { a["a/chain.go"] += oldSeed },
		"no program in Go":         func(_, a map[string]string) { a["a/chain.go"] = testSeed },
		"no program in the site":   func(_, a map[string]string) { a["b/addresses.ts"] = testMint },
		"another one in Anchor":    func(r, _ map[string]string) { r["Anchor.toml"] = otherProgram },
		"another one in the IDL":   func(r, _ map[string]string) { r["idl/staking.json"] = "{}" },
		"the mint isn't in README": func(r, _ map[string]string) { r["README.md"] = testProgram },
		"two libraries": func(r, _ map[string]string) {
			r["other/Cargo.toml"] = "[package]\nname = \"rules\"\n\n[lib]\ncrate-type = [\"cdylib\"]\nname = \"staking\"\n"
		},
	} {
		repo, a := source(), app()
		change(repo, a)
		if err := check(repo, a); err == nil {
			t.Errorf("%s: no error", name)
		}
	}
	a := app()
	a["docs.md"] = "It was at " + unlike
	if err := check(source(), a); err != nil {
		t.Error(err)
	}
	if err := check(source(), a, solana.MustPublicKeyFromBase58(unlike)); err == nil {
		t.Error("the old program is still named")
	}
}

func TestNewIdsReplaceTheOldOnesEverywhere(t *testing.T) {
	const program, seed = "7Np41oeYqPefeNQEHSv1UDhYrehxin3NStELsSKCT4K2", "ram-other"
	repo, site := folder(t, source()), folder(t, app())
	p, err := readProject(repo)
	if err != nil {
		t.Fatal(err)
	}
	changed, err := p.setIds(solana.MustPublicKeyFromBase58(program), seed, repo, site)
	if err != nil {
		t.Fatal(err)
	}
	if len(changed) != 7 {
		t.Errorf("changed %v", changed)
	}
	now, err := readProject(repo)
	if err != nil {
		t.Fatal(err)
	}
	if now.program.String() != program || now.ramSeed != seed || now.ramMint == p.ramMint {
		t.Errorf("%+v", now)
	}
	if err := now.checkIds(repo, site, p.program, p.ramMint); err != nil {
		t.Error(err)
	}
	for _, bad := range []string{"", strings.Repeat("x", 33), `a"b`, "a b"} {
		if _, err := now.setIds(now.program, bad, repo); err == nil {
			t.Errorf("took the seed %q", bad)
		}
	}
}
