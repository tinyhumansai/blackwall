package main

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"regexp"

	"github.com/gagliardetto/solana-go"
)

// tinyMint is the token that people lock. The program takes any mint at `initialize`, so this
// is the one place that says which.
var tinyMint = solana.MustPublicKeyFromBase58("2AF7CqwieUjUPALL7icuZtL3X7wENdjUjGBMmfV2pump")

// The two files that decide the addresses. Everything else has to follow them.
const (
	idSource       = "program/src/lib.rs"
	constantSource = "program/src/constants.rs"
)

// project is what the program's source says about itself.
type project struct {
	program, ramMint    solana.PublicKey
	ramSeed             string
	ramName, ramURI     string
	locksName, locksURI string
}

// readProject reads the files that are checked out.
func readProject(repo string) (project, error) {
	return projectFrom(func(name string) ([]byte, error) { return os.ReadFile(filepath.Join(repo, name)) })
}

// committedProject reads the files of a commit. What is deployed is built from one, whatever is checked
// out.
func committedProject(ctx context.Context, repo, commit string) (project, error) {
	return projectFrom(func(name string) ([]byte, error) { return gitBytes(ctx, repo, "show", commit+":"+name) })
}

func projectFrom(read func(name string) ([]byte, error)) (project, error) {
	var p project
	lib, err := read(idSource)
	if err != nil {
		return p, err
	}
	constants, err := read(constantSource)
	if err != nil {
		return p, err
	}
	id := regexp.MustCompile(`(?m)^declare_id!\("([^"]+)"\);`).FindSubmatch(lib)
	if id == nil {
		return p, errors.New("no declare_id! in " + idSource)
	}
	if p.program, err = solana.PublicKeyFromBase58(string(id[1])); err != nil {
		return p, err
	}
	for name, to := range map[string]*string{
		"RAM_SEED": &p.ramSeed, "RAM_NAME": &p.ramName, "RAM_URI": &p.ramURI,
		"LOCK_COLLECTION_NAME": &p.locksName, "LOCK_COLLECTION_URI": &p.locksURI,
	} {
		found := regexp.MustCompile(`(?m)^pub const ` + name + `: [^=]+ = b?"([^"]+)";`).FindSubmatch(constants)
		if found == nil {
			return p, fmt.Errorf("no %s in %s", name, constantSource)
		}
		*to = string(found[1])
	}
	p.ramMint, err = p.address([]byte(p.ramSeed))
	return p, err
}

// address is one that the program derives from these seeds.
func (p project) address(seeds ...[]byte) (solana.PublicKey, error) {
	key, _, err := solana.FindProgramAddress(seeds, p.program)
	return key, err
}

// must is address for seeds that are known to work.
func (p project) must(seed string) solana.PublicKey {
	key, err := p.address([]byte(seed))
	if err != nil {
		panic(err)
	}
	return key
}

// The program's other accounts.
func (p project) config() solana.PublicKey     { return p.must("config") }
func (p project) vault() solana.PublicKey      { return p.must("vault") }
func (p project) ramVault() solana.PublicKey   { return p.must("ram_vault") }
func (p project) collection() solana.PublicKey { return p.must("lock_collection") }
