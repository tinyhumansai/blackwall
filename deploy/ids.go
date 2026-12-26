package main

import (
	"bytes"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/gagliardetto/solana-go"
)

// alike is how many first characters make two addresses or seeds look the same to people, and
// so likely an old one that was forgotten.
const alike = 4

var (
	word = regexp.MustCompile(`[0-9A-Za-z_-]+`)
	// From [lib] to a name in it, before the next section starts a line.
	library = regexp.MustCompile(`(?m)^\[lib\]
(?:[^\[
].*
|
)*name = "staking"`)
)

// checkIds looks through every file in git, in this repository and in the application's if
// there is one. All must name the same program, RAM mint and seed, and none an old one.
func (p project) checkIds(repo, app string, old ...solana.PublicKey) error {
	var wrong []error
	complain := func(format string, args ...any) { wrong = append(wrong, fmt.Errorf(format, args...)) }

	ours, err := textFiles(repo)
	if err != nil {
		return err
	}
	program, mint := p.program.String(), p.ramMint.String()
	for name, want := range map[string]string{"Anchor.toml": program, "idl/staking.json": program, "README.md": program} {
		if !strings.Contains(ours[name], want) {
			complain("%s doesn't name the program %s", name, want)
		}
	}
	for _, name := range []string{constantSource, "README.md"} {
		if !strings.Contains(ours[name], mint) {
			complain("%s doesn't name the RAM mint %s", name, mint)
		}
	}
	// solana-verify builds the first one that it finds.
	var libraries []string
	for name, text := range ours {
		if filepath.Base(name) == "Cargo.toml" && library.MatchString(text) {
			libraries = append(libraries, name)
		}
	}
	if len(libraries) != 1 {
		slices.Sort(libraries)
		complain("one library must be called staking, or a verified build can pick the wrong one: %v", libraries)
	}
	for _, bad := range p.strangers(ours, old) {
		complain("%s", bad)
	}
	if app == "" {
		return errors.Join(wrong...)
	}
	theirs, err := textFiles(app)
	if err != nil {
		return err
	}
	for _, kind := range []string{".go", ".ts"} {
		found := false
		for name, text := range theirs {
			found = found || filepath.Ext(name) == kind && strings.Contains(text, program)
		}
		if !found {
			complain("no %s file of the application names the program %s", kind, program)
		}
	}
	for _, bad := range p.strangers(theirs, old) {
		complain("the application: %s", bad)
	}
	return errors.Join(wrong...)
}

// strangers lists words that are an old address, or look like one of ours but aren't.
func (p project) strangers(files map[string]string, old []solana.PublicKey) []string {
	program, mint := p.program.String(), p.ramMint.String()
	var bad []string
	for name, text := range files {
		if base := filepath.Base(name); base == "Cargo.lock" || strings.HasPrefix(name, "deploy/") {
			continue // This tool's own tests use made-up ones.
		}
		for _, w := range word.FindAllString(text, -1) {
			address := len(w) >= 40 && len(w) <= 44 && w != program && w != mint &&
				(w[:alike] == program[:alike] || w[:alike] == mint[:alike])
			seed := len(w) == len(p.ramSeed) && w != p.ramSeed && w[:alike+1] == p.ramSeed[:alike+1]
			gone := slices.ContainsFunc(old, func(k solana.PublicKey) bool { return strings.Contains(w, k.String()) })
			if address || seed || gone {
				bad = append(bad, name+" names "+w)
			}
		}
	}
	slices.Sort(bad)
	return slices.Compact(bad)
}

// textFiles reads every file that git tracks in dir, by its path there.
func textFiles(dir string) (map[string]string, error) {
	out, err := exec.Command("git", "-C", dir, "ls-files", "-z").Output()
	if err != nil {
		return nil, fmt.Errorf("listing the files of %s: %w", dir, err)
	}
	files := map[string]string{}
	for name := range strings.SplitSeq(strings.TrimRight(string(out), "\x00"), "\x00") {
		info, err := os.Lstat(filepath.Join(dir, name))
		if err != nil || !info.Mode().IsRegular() {
			continue // Deleted, a link, or another repository inside this one.
		}
		text, err := os.ReadFile(filepath.Join(dir, name))
		if err != nil {
			return nil, err
		}
		if !bytes.Contains(text, []byte{0}) {
			files[name] = string(text)
		}
	}
	return files, nil
}

// setIds writes a new program address and seed over the old ones, in every file that git tracks
// in these folders. It returns the files it changed.
func (p project) setIds(program solana.PublicKey, seed string, folders ...string) ([]string, error) {
	if seed == "" || len(seed) > 32 || word.FindString(seed) != seed {
		return nil, errors.New("a seed is 1 to 32 letters, digits, - or _")
	}
	next := project{program: program, ramSeed: seed}
	mint, err := next.address([]byte(seed))
	if err != nil {
		return nil, err
	}
	swap := strings.NewReplacer(p.program.String(), program.String(), p.ramMint.String(), mint.String(), p.ramSeed, seed)
	var changed []string
	for _, folder := range folders {
		files, err := textFiles(folder)
		if err != nil {
			return changed, err
		}
		for name, text := range files {
			after := swap.Replace(text)
			if after == text || strings.HasPrefix(name, "deploy/") {
				continue
			}
			path := filepath.Join(folder, name)
			info, err := os.Stat(path)
			if err != nil {
				return changed, err
			}
			if err := os.WriteFile(path, []byte(after), info.Mode().Perm()); err != nil {
				return changed, err
			}
			changed = append(changed, path)
		}
	}
	slices.Sort(changed)
	return changed, nil
}
