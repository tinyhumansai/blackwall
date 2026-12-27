package main

import (
	"bytes"
	"context"
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/gagliardetto/solana-go"
)

// elfLength is the feature of SIMD-0433. Since it is active an upgrade gives the account of the code
// the size of the new file, and pays for that from the buffer. Before, the account had to be extended
// first, and SIMD-0685 will remove that instruction.
var elfLength = solana.MustPublicKeyFromBase58("EhisBfVtGvEA8bVCVN5VMaYEaX6iTfoUrmcDi8LY7Kxy")

// leastExtension is the least by which the loader extends an account, except near its greatest size.
const leastExtension = 10_240

// What comes after an upgrade. README.md explains the order.
const (
	nextWithMoves = `  next, in this order:
  1. publish: until then explorers show the old interface, and a program that isn't verified
  2. turn moves on in the site's server
  from now on never put back a server older than the one that runs now: it can't read moved RAM, and
  fails for every agent that has some. Turning moves off again is always safe`
	nextWithoutMoves = `  next: publish. Until then explorers show another interface, and a program that isn't verified
  this program can't move stakes, so moves must be off in the site's server
  if anyone has ever moved RAM, that stays on chain. Never put back a server that can't read it`
	lookYourself = `  careful: nothing here shows how many servers answered. Look at the image of each one:
    kubectl get pods -A -o custom-columns=POD:.metadata.name,IMAGE:.spec.containers[*].image,READY:.status.containerStatuses[*].ready`
)

// liveCode is what the loader holds for a program.
type liveCode struct {
	address   solana.PublicKey
	lamports  uint64
	slot      uint64
	code      []byte
	authority solana.PublicKey // Zero if nobody can upgrade it.
}

// readCode is nil if there is no program at this address.
func readCode(ctx context.Context, c *chain, id solana.PublicKey) (*liveCode, error) {
	account, err := c.account(ctx, id)
	if err != nil || account == nil || account.Owner == solana.SystemProgramID {
		return nil, err
	}
	if account.Owner != loader {
		return nil, errors.New("another kind of account is at the program's address")
	}
	address, err := codeAddress(id)
	if err != nil {
		return nil, err
	}
	holder, err := c.account(ctx, address)
	if err != nil {
		return nil, err
	}
	if holder == nil || holder.Owner != loader {
		return nil, errClosed
	}
	data := holder.Data.GetBinary()
	code, authority, err := programCode(data)
	if err != nil {
		return nil, err
	}
	return &liveCode{address, holder.Lamports, binary.LittleEndian.Uint64(data[4:]), code, authority}, nil
}

// is reports whether this is the file. Room to grow is filled with zeros.
func (l *liveCode) is(file []byte) bool {
	return len(l.code) >= len(file) && bytes.Equal(l.code[:len(file)], file) && len(bytes.Trim(l.code[len(file):], "\x00")) == 0
}

// size is that of the account.
func (l *liveCode) size() int { return codeHeader + len(l.code) }

// resizes is whether the loader gives the account the size of the new file itself.
func resizes(ctx context.Context, c *chain) (bool, error) {
	feature, err := c.account(ctx, elfLength)
	if err != nil || feature == nil {
		return false, err
	}
	data := feature.Data.GetBinary()
	return len(data) == 9 && data[0] == 1, nil
}

// extension is by how many bytes the account has to grow before the upgrade.
func (l *liveCode) extension(ctx context.Context, c *chain, file []byte) (int, error) {
	if len(l.code) >= len(file) {
		return 0, nil
	}
	if done, err := resizes(ctx, c); done || err != nil {
		return 0, err
	}
	return max(len(file)-len(l.code), leastExtension), nil
}

func (w *work) upgrade(ctx context.Context) error {
	file, err := w.toDeploy()
	if err != nil {
		return err
	}
	id := w.project.program
	old, err := readCode(ctx, w.chain, id)
	if err != nil {
		return err
	}
	if old == nil {
		return errors.New("there is no program to upgrade: that is for the deploy step")
	}
	if !old.is(file) {
		if err := w.replace(ctx, old, file); err != nil {
			return err
		}
	}
	if err := mustBeThere(ctx, w.chain, w.project, file); err != nil {
		return err
	}
	if err := waitForProgram(ctx, w.chain, old.address); err != nil {
		return err
	}
	if canMove(file) {
		w.say("%s", nextWithMoves)
	} else {
		w.say("%s", nextWithoutMoves)
	}
	return nil
}

// replace upgrades the program. The buffer comes first: until the last transaction the old program
// runs, and what was paid can come back.
func (w *work) replace(ctx context.Context, old *liveCode, file []byte) error {
	c, id := w.chain, w.project.program
	w.say("  on chain   %d bytes, hash %s\n  the build  %d bytes, hash %s, commit %s", len(old.code), codeHash(old.code), len(file), codeHash(file), w.commit)
	if err := errors.Join(old.ours(c), w.sameIds(), w.sameRAM(ctx), checkCommit(ctx, w.repo, w.source, w.commit),
		w.serversReady(ctx, old, file), w.enoughToUpgrade(ctx, old, file), w.contains(ctx, old)); err != nil {
		return err
	}
	w.say("  checked: build, addresses, RAM, commit, authority, server, balance")
	buffer, err := (upload{chain: c, between: 5 * w.poll, onError: 2 * time.Second}).run(ctx, file)
	if err != nil {
		return err
	}
	more, err := old.extension(ctx, c, file)
	if err != nil {
		return err
	}
	key := c.key.PublicKey()
	if more > 0 {
		ix := extendProgram(old.address, id, key, uint32(more))
		if err := c.do(ctx, fmt.Sprintf("making room for %d more bytes", more), 100_000, []solana.Instruction{ix}); err != nil {
			return err
		}
	}
	// The loader changes a program once in a slot, and the extension counts.
	if err := waitForProgram(ctx, c, old.address); err != nil {
		return err
	}
	if err := w.sameBuffer(ctx, buffer, file); err != nil {
		return err
	}
	ix := upgradeProgram(old.address, id, buffer, key)
	return c.do(ctx, "upgrading the program", 100_000, []solana.Instruction{ix})
}

// sameBuffer reads what is about to go live once more, and compares it with -hash.
func (w *work) sameBuffer(ctx context.Context, buffer solana.PublicKey, file []byte) error {
	there, err := w.account(ctx, buffer)
	if err != nil {
		return err
	}
	if there == nil || there.Owner != loader {
		return errors.New("the buffer is gone")
	}
	code, err := bufferCode(there.Data.GetBinary(), w.key, len(file))
	if err != nil {
		return err
	}
	if got := codeHash(code); got != w.hash {
		return fmt.Errorf("the buffer %s has the hash %s, not %s: nothing was upgraded", buffer, got, w.hash)
	}
	w.say("  the buffer on chain has the hash %s", w.hash)
	return nil
}

// sameRAM makes sure that the commit's seed gives the RAM that is live.
func (w *work) sameRAM(ctx context.Context) error {
	p := w.project
	config := p.config()
	there, err := w.account(ctx, config)
	if err != nil {
		return err
	}
	if there == nil || there.Owner != p.program {
		w.say("  it isn't initialized, so there is no RAM yet")
		return nil
	}
	if _, err := checkMint(ctx, w.chain, p.ramMint, &config, 6, ""); err != nil {
		return fmt.Errorf("the RAM of this commit isn't the live one: %w", err)
	}
	return nil
}

// contains finds out whether the commit has everything that is live. If it doesn't, or nobody knows,
// a person has to say so once more.
func (w *work) contains(ctx context.Context, old *liveCode) error {
	live, err := w.liveCommits(ctx, old)
	if err != nil {
		return err
	}
	for _, commit := range live {
		if _, err := git(ctx, w.repo, "merge-base", "--is-ancestor", commit, w.commit); err == nil {
			w.say("  the commit contains %s, which is live", commit)
			return nil
		}
	}
	if len(live) == 0 {
		w.say("  careful: neither a build here nor the record on chain says which commit is live,\n  so nobody knows whether %s contains it", w.commit)
	} else {
		w.say("  careful: %s doesn't contain %s, which is live. Whatever that added or repaired is gone after this", w.commit, strings.Join(live, " or "))
	}
	w.replaces = codeHash(old.code)[:8]
	return nil
}

// liveCommits lists the commits that may be live: those whose build is here with the same hash, and that
// of the record on chain, if it is about this deployment.
func (w *work) liveCommits(ctx context.Context, old *liveCode) ([]string, error) {
	paths, err := w.allBuilds()
	if err != nil {
		return nil, err
	}
	var live []string
	for _, path := range paths {
		file, err := os.ReadFile(path)
		if err != nil {
			return nil, err
		}
		if codeHash(file) == codeHash(old.code) {
			live = append(live, filepath.Base(filepath.Dir(path)))
		}
	}
	if len(live) > 0 {
		return live, nil
	}
	there, err := w.account(ctx, recordAddress(w.key, w.project.program))
	if err != nil || there == nil || there.Owner != verifier {
		return nil, err
	}
	if says, err := parseRecord(there.Data.GetBinary()); err == nil && says.slot == old.slot {
		live = append(live, says.commit)
	}
	return live, nil
}

// allBuilds lists the program files that the build step made here.
func (w *work) allBuilds() ([]string, error) {
	return filepath.Glob(filepath.Join(filepath.Dir(w.builds.folder()), "*", "staking.so"))
}

func (l *liveCode) ours(c *chain) error {
	switch l.authority {
	case c.key.PublicKey():
		return nil
	case solana.PublicKey{}:
		return errors.New("nobody can upgrade it")
	}
	return fmt.Errorf("only %s can upgrade it", l.authority)
}

// enoughToUpgrade says what the upgrade costs and compares the wallet with it.
func (w *work) enoughToUpgrade(ctx context.Context, old *liveCode, file []byte) error {
	more, err := old.extension(ctx, w.chain, file)
	if err != nil {
		return err
	}
	fits, err := resizes(ctx, w.chain)
	if err != nil {
		return err
	}
	size := old.size() + more
	if fits {
		size = codeHeader + len(file)
	}
	resized, err := w.rent(ctx, size)
	if err != nil {
		return err
	}
	full, err := w.rent(ctx, bufferHeader+len(file))
	if err != nil {
		return err
	}
	address, err := bufferAddress(w.key, file)
	if err != nil {
		return err
	}
	paid, err := w.lamports(ctx, address)
	if err != nil {
		return err
	}
	has, err := w.lamports(ctx, w.key)
	if err != nil {
		return err
	}
	// Less than nothing if the new file is smaller.
	stays := int64(resized) - int64(old.lamports)
	fees := w.uploadFees(file)
	needs := full - min(paid, full) + fees + laterSteps
	back := int64(full)
	if more > 0 {
		needs += uint64(max(stays, 0))
	} else {
		back -= stays
	}
	where := "stays"
	if stays < 0 {
		where = "comes out of it"
	}
	w.say("  the code's account goes from %d to %d bytes, and this %s: %s", old.size(), size, where, sol(max(stays, -stays)))
	w.say("  the buffer holds %s, of which %s is paid already", sol(int64(full)), sol(int64(paid)))
	w.say("  the upgrade gives %s of it back", sol(back))
	w.say("  the fees are at most %s, and publish takes less than %s", sol(int64(fees)), sol(int64(laterSteps)))
	return w.has(has, needs)
}

// serversReady makes sure that the site can live with the new program. Only the first version that moves
// stakes needs that: afterwards nothing about the site may hold up a repair.
func (w *work) serversReady(ctx context.Context, old *liveCode, file []byte) error {
	if canMove(old.code) || !canMove(file) {
		if canMove(old.code) && !canMove(file) {
			w.say("  careful: this program can't move stakes. Turn moves off in the site's server first")
		}
		return nil
	}
	err := w.site().readsMoves(ctx)
	switch {
	case errors.Is(err, errSiteDown) && w.siteDown:
		w.say("  careful: %v. When it is back its server must be one that can read moves, with moves off:\n  an older one fails for every agent that someone moved RAM to", err)
	case errors.Is(err, errSiteDown):
		return fmt.Errorf("%w. If that can't wait: -site-down", err)
	case err != nil:
		return err
	}
	w.say("%s", lookYourself)
	return nil
}

// asks is how often readsMoves asks, so that it finds a server that is still old among several.
const asks = 10

var errSiteDown = errors.New("the site doesn't answer")

// readsMoves makes sure that every server that answers counts RAM that was moved, and doesn't offer moves
// yet. An older one fails for every agent that someone moved RAM to.
func (s site) readsMoves(ctx context.Context) error {
	base, err := url.Parse(s.project.ramURI)
	if err != nil {
		return err
	}
	address := base.JoinPath("..", "api", "ram").String()
	var down error
	for range asks {
		answer, body, err := s.ask(ctx, http.MethodGet, address, nil)
		if ctx.Err() != nil {
			return ctx.Err()
		}
		if err == nil && (answer.StatusCode >= 500 || answer.StatusCode == http.StatusForbidden || answer.StatusCode == http.StatusTooManyRequests) {
			err = fmt.Errorf("%s answers %d", address, answer.StatusCode)
		}
		if err != nil {
			down = fmt.Errorf("%w: %w", errSiteDown, err)
			continue // Another server may answer, and be the wrong one.
		}
		var says struct{ Moves *bool }
		if answer.StatusCode != http.StatusOK || json.Unmarshal(body, &says) != nil || says.Moves == nil {
			return fmt.Errorf("%s doesn't say \"moves\": a server is too old for the new program. Put the new one there first, on every replica", address)
		}
		if *says.Moves {
			return fmt.Errorf("%s offers moves already, which the program can't do yet: turn them off until the upgrade is done", address)
		}
	}
	return down
}

// refund closes the buffers that uploads left, and gets their SOL back.
func (w *work) refund(ctx context.Context) error {
	var buffers []solana.PublicKey
	if w.buffer != "" {
		buffer, err := solana.PublicKeyFromBase58(w.buffer)
		if err != nil {
			return fmt.Errorf("-buffer: %w", err)
		}
		buffers = append(buffers, buffer)
	}
	// A buffer's address follows from its file, and every build is still here.
	built, err := w.allBuilds()
	if err != nil {
		return err
	}
	for _, path := range built {
		file, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		buffer, err := bufferAddress(w.key, file)
		if err != nil {
			return err
		}
		buffers = append(buffers, buffer)
	}
	header, found := append([]byte{1, 0, 0, 0, 1}, w.key[:]...), 0
	seen := map[solana.PublicKey]bool{}
	var dry error
	for _, buffer := range buffers {
		if seen[buffer] {
			continue
		}
		seen[buffer] = true
		there, err := w.account(ctx, buffer)
		if err != nil {
			return err
		}
		if there == nil || there.Owner != loader || !bytes.HasPrefix(there.Data.GetBinary(), header) {
			if buffer.String() == w.buffer {
				return fmt.Errorf("%s isn't a buffer of ours", buffer)
			}
			continue
		}
		found++
		w.say("  buffer %s holds %s", buffer, sol(int64(there.Lamports)))
		err = w.do(ctx, "closing the buffer", 10_000, []solana.Instruction{closeBuffer(buffer, w.key)})
		if errors.Is(err, errDryRun) {
			dry = err
		} else if err != nil {
			return err
		}
	}
	if found == 0 {
		w.say("  no buffer is left")
	}
	return dry
}
