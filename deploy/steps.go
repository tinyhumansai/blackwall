package main

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"net/http"
	"strings"
	"time"

	"github.com/gagliardetto/solana-go"
)

// laterSteps is more than initialize, publish and open cost together. README.md has the real sums.
const laterSteps uint64 = 1e8

// file is the commit's program file, after everything that can be told from the file and the commit alone.
func (w *work) file() ([]byte, error) {
	file, err := w.builds.file()
	if err != nil {
		return nil, err
	}
	here, err := readProject(w.repo)
	if err != nil {
		return nil, err
	}
	p := w.project
	if p.program != here.program || p.ramSeed != here.ramSeed {
		return nil, fmt.Errorf("commit %s declares the program %s and RAM %s, but %s and %s are checked out here",
			w.commit, p.program, p.ramMint, here.program, here.ramMint)
	}
	for what, part := range map[string][]byte{"address": p.program[:], "seed of RAM": []byte(p.ramSeed)} {
		if !bytes.Contains(file, part) {
			return nil, fmt.Errorf("the program file of %s doesn't have the %s that the commit declares", w.commit, what)
		}
	}
	return file, nil
}

// toDeploy is file for the steps that put it on chain. The build is in a folder where anything could
// have changed it, so only a hash from elsewhere says that it is the right one.
func (w *work) toDeploy() ([]byte, error) {
	file, err := w.file()
	if err != nil {
		return nil, err
	}
	if got := codeHash(file); got != w.hash {
		return nil, fmt.Errorf("the program file has the hash %s, not %s that -hash says", got, w.hash)
	}
	w.goesLive = w.hash
	return file, nil
}

func (w *work) site() site {
	return site{client: w.web(), project: w.project, files: w.files, lock: w.lock}
}

func (w *work) ids(context.Context) error {
	folders := []string{w.repo}
	if w.app != "" {
		folders = append(folders, w.app)
	}
	if w.program != "" || w.seed != "" {
		program, err := solana.PublicKeyFromBase58(w.program)
		if err != nil {
			return fmt.Errorf("-program: %w", err)
		}
		changed, err := w.project.setIds(program, w.seed, folders...)
		if err != nil {
			return err
		}
		fmt.Fprintf(w.out, "  changed:\n    %s\n", strings.Join(changed, "\n    "))
		if w.project, err = readProject(w.repo); err != nil {
			return err
		}
	}
	if err := w.sameIds(); err != nil {
		return err
	}
	fmt.Fprintf(w.out, "  every file names the program %s and RAM %s\n", w.project.program, w.project.ramMint)
	return nil
}

func (w *work) sameIds() error {
	var old []solana.PublicKey
	for text := range strings.SplitSeq(w.old, ",") {
		if text == "" {
			continue
		}
		key, err := solana.PublicKeyFromBase58(strings.TrimSpace(text))
		if err != nil {
			return fmt.Errorf("-old: %w", err)
		}
		old = append(old, key)
	}
	return w.project.checkIds(w.repo, w.app, old...)
}

func (w *work) build(ctx context.Context) error {
	if err := errors.Join(w.sameIds(), checkCommit(ctx, w.repo, w.source, w.commit)); err != nil {
		return err
	}
	if err := w.builds.run(ctx); err != nil {
		return err
	}
	_, err := w.file()
	return err
}

// preflight checks all that can be wrong before anything is paid, and names all of it at once.
func (w *work) preflight(ctx context.Context) error {
	file, err := w.toDeploy()
	return errors.Join(err, w.sameIds(), checkCommit(ctx, w.repo, w.source, w.commit),
		w.rightProgramKey(), w.site().ready(ctx), w.enough(ctx, file), w.done())
}

func (w *work) done() error {
	w.say("  checked: build, addresses, commit, keys, site, balance")
	return nil
}

func (w *work) rightProgramKey() error {
	key, err := readKey(w.programKey)
	if err == nil && key.PublicKey() != w.project.program {
		err = fmt.Errorf("-program-key is the key of %s, not of the program", key.PublicKey())
	}
	return err
}

// enough compares the wallet with what is still to pay.
func (w *work) enough(ctx context.Context, file []byte) error {
	key := w.key
	has, err := w.lamports(ctx, key)
	if err != nil {
		return err
	}
	code, err := codeAddress(w.project.program)
	if err != nil {
		return err
	}
	buffer, err := bufferAddress(key, file)
	if err != nil {
		return err
	}
	early, err := w.lamports(ctx, code)
	if err != nil {
		return err
	}
	there, err := w.account(ctx, w.project.program)
	if err != nil {
		return err
	}
	needs := laterSteps
	if there == nil || there.Owner != loader {
		if early > 0 {
			w.say("  careful: someone sent SOL to %s, where the code goes, and the loader may refuse because of it", code)
		}
		for _, size := range []int{codeHeader + len(file), programSize} {
			rent, err := w.rent(ctx, size)
			if err != nil {
				return err
			}
			needs += rent
		}
		needs += w.uploadFees(file)
		// What an earlier run put in the buffer comes back.
		paid, err := w.lamports(ctx, buffer)
		if err != nil {
			return err
		}
		needs -= min(paid, needs)
	}
	return w.has(has, needs)
}

// uploadFees is what an upload and the transactions around it pay, if every part lands once.
func (w *work) uploadFees(file []byte) uint64 {
	return uint64(len(file)/chunk+5) * (5000 + w.options.price*writeUnits/1_000_000 + 1)
}

func (w *work) has(has, needs uint64) error {
	w.say("  the wallet %s has %s, and all steps need at most %s", w.key, sol(int64(has)), sol(int64(needs)))
	if has < needs {
		return fmt.Errorf("the wallet has too little: send it %s", sol(int64(needs-has)))
	}
	return nil
}

func (w *work) deploy(ctx context.Context) error {
	file, err := w.toDeploy()
	if err != nil {
		return err
	}
	if there, err := compareProgram(ctx, w.chain, w.project.program, file); err != nil || there {
		return err
	}
	if err := w.preflight(ctx); err != nil {
		return err
	}
	key, err := readKey(w.programKey)
	if err != nil {
		return err
	}
	if _, err := (upload{chain: w.chain, between: 5 * w.poll, onError: 2 * time.Second}).run(ctx, file); err != nil {
		return err
	}
	return deployProgram(ctx, w.chain, key, file)
}

func (w *work) initialize(ctx context.Context) error {
	file, err := w.file()
	if err != nil {
		return err
	}
	return initialize(ctx, w.chain, w.project, file, w.site())
}

func (w *work) open(ctx context.Context) error {
	file, err := w.file()
	if err != nil {
		return err
	}
	if err := w.sameIds(); err != nil {
		return err
	}
	return open(ctx, w.chain, w.project, file, w.site())
}

func (w *work) publish(ctx context.Context) error {
	file, err := w.file()
	if err != nil {
		return err
	}
	if err := mustBeThere(ctx, w.chain, w.project, file); err != nil {
		return err
	}
	if err := checkCommit(ctx, w.repo, w.source, w.commit); err != nil {
		return err
	}
	idl, err := gitBytes(ctx, w.repo, "show", w.commit+":idl/staking.json")
	if err != nil {
		return err
	}
	// A dry run shows both.
	first := publishIDL(ctx, w.chain, w.project.program, idl)
	if first != nil && !errors.Is(first, errDryRun) {
		return first
	}
	if err := errors.Join(writeRecord(ctx, w.chain, w.project.program, w.source, w.commit), first); err != nil {
		return err
	}
	if w.cluster != "mainnet" {
		w.say("  the public verification is only for mainnet")
		return nil
	}
	r := w.remote()
	if r.verified(ctx, w.project.program, codeHash(file)) == nil {
		return nil
	}
	if err := w.allow(); err != nil {
		return err
	}
	return r.verify(ctx, w.project.program, w.key, codeHash(file))
}

func (w *work) remote() remote {
	return remote{client: &http.Client{Timeout: time.Minute}, base: verifyServer, poll: 15 * time.Second, limit: 20 * time.Minute, out: w.out}
}

func (w *work) retire(ctx context.Context) error {
	old, err := solana.PublicKeyFromBase58(w.retired)
	if err != nil {
		return fmt.Errorf("-retired: %w", err)
	}
	w.changes = old
	return retire(ctx, w.chain, old, w.project.program, w.lose)
}
