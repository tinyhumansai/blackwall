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
	"time"

	"github.com/gagliardetto/solana-go"
)

// elfLength is the feature of SIMD-0433. Since it is active an upgrade gives the account of the code
// the size of the new file, and pays for that from the buffer. Before, the account had to be extended
// first, and SIMD-0685 will remove that instruction.
var elfLength = solana.MustPublicKeyFromBase58("EhisBfVtGvEA8bVCVN5VMaYEaX6iTfoUrmcDi8LY7Kxy")

// leastExtension is the least by which the loader extends an account, except near its greatest size.
const leastExtension = 10_240

// afterUpgrade is the rest of the order that README.md explains.
const afterUpgrade = `  next, in this order:
  1. publish: until then explorers show the old interface, and a program that isn't verified
  2. turn moves on in the site's server
  from now on never put back a server older than the one that runs now: it can't read moved RAM, and
  fails for every agent that has some. Turning moves off again is always safe`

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

// extension is by how many bytes the account has to grow before the upgrade.
func (l *liveCode) extension(ctx context.Context, c *chain, file []byte) (int, error) {
	if len(l.code) >= len(file) {
		return 0, nil
	}
	feature, err := c.account(ctx, elfLength)
	if err != nil {
		return 0, err
	}
	if feature != nil && len(feature.Data.GetBinary()) == 9 && feature.Data.GetBinary()[0] == 1 {
		return 0, nil // The upgrade does it.
	}
	return max(len(file)-len(l.code), leastExtension), nil
}

func (w *work) upgrade(ctx context.Context) error {
	file, err := w.builds.file()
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
	w.say("%s", afterUpgrade)
	return nil
}

// replace upgrades the program. The buffer comes first: until the last transaction the old program
// runs, and what was paid can come back.
func (w *work) replace(ctx context.Context, old *liveCode, file []byte) error {
	c, id := w.chain, w.project.program
	w.say("  on chain   %d bytes, hash %s\n  the build  %d bytes, hash %s, commit %s", len(old.code), codeHash(old.code), len(file), codeHash(file), w.commit)
	if err := errors.Join(old.ours(c), w.sameIds(), checkCommit(ctx, w.repo, w.source, w.commit),
		w.site().readsMoves(ctx), w.enoughToUpgrade(ctx, old, file)); err != nil {
		return err
	}
	w.say("  checked: build, addresses, commit, authority, server, balance")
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
	ix := upgradeProgram(old.address, id, buffer, key)
	return c.do(ctx, "upgrading the program", 100_000, []solana.Instruction{ix})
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
	size := old.size() + more
	if more == 0 && len(old.code) < len(file) {
		size = codeHeader + len(file)
	}
	grown, err := w.rent(ctx, size)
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
	stays := grown - min(old.lamports, grown)
	fees := w.uploadFees(file)
	needs := full - min(paid, full) + fees + laterSteps
	if more > 0 {
		needs += stays
	}
	w.say("  the code's account grows from %d to %d bytes, and this stays: %s", old.size(), size, sol(int64(stays)))
	w.say("  the buffer holds %s, of which %s is paid already", sol(int64(full)), sol(int64(paid)))
	back := full
	if more == 0 {
		back -= min(stays, full)
	}
	w.say("  the upgrade gives %s of it back", sol(int64(back)))
	w.say("  the fees are at most %s, and publish takes less than %s", sol(int64(fees)), sol(int64(laterSteps)))
	return w.has(has, needs)
}

// asks is how often readsMoves asks, so that it finds a server that is still old among several.
const asks = 10

// readsMoves makes sure that every server of the site counts RAM that was moved, and doesn't offer moves
// yet. An older one fails for every agent that someone moved RAM to.
func (s site) readsMoves(ctx context.Context) error {
	base, err := url.Parse(s.project.ramURI)
	if err != nil {
		return err
	}
	address := base.JoinPath("..", "api", "ram").String()
	for range asks {
		answer, body, err := s.ask(ctx, http.MethodGet, address, nil)
		if err != nil {
			return err
		}
		var says struct{ Moves *bool }
		if answer.StatusCode != http.StatusOK || json.Unmarshal(body, &says) != nil || says.Moves == nil {
			return fmt.Errorf("%s doesn't say \"moves\": a server is too old for the new program. Put the new one there first, on every replica", address)
		}
		if *says.Moves {
			return fmt.Errorf("%s offers moves already, which the program can't do yet: turn them off until the upgrade is done", address)
		}
	}
	return nil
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
	built, err := filepath.Glob(filepath.Join(filepath.Dir(w.builds.folder()), "*", "staking.so"))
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
