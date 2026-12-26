package main

import (
	"context"
	"errors"
	"fmt"

	"github.com/gagliardetto/solana-go"
	"github.com/gagliardetto/solana-go/rpc"
)

// retire closes an old deployment for good and gets the SOL of its code back. First it reports what
// is still inside, and that must be nothing, or lose must name exactly what is lost with it.
func retire(ctx context.Context, c *chain, old, current solana.PublicKey, lose string) error {
	if old == current {
		return errors.New("that is the current program, not an old one")
	}
	account, err := c.account(ctx, old)
	if err != nil {
		return err
	}
	if account == nil || account.Owner != loader {
		return fmt.Errorf("there is no program at %s", old)
	}
	code, err := codeAddress(old)
	if err != nil {
		return err
	}
	holder, err := c.account(ctx, code)
	if err != nil {
		return err
	}
	if holder == nil {
		c.say("  it is closed already")
		return nil
	}
	_, authority, err := programCode(holder.Data.GetBinary())
	if err != nil {
		return err
	}
	c.say("  %s gets %s back from the code", authority, sol(int64(holder.Lamports)))
	inside, err := inside(ctx, c, project{program: old})
	if err != nil {
		return err
	}
	if authority != c.key.PublicKey() {
		return fmt.Errorf("only %s can close it", authority)
	}
	if nothing := loss(0, 0); inside != nothing && lose != inside {
		return fmt.Errorf("closing it would destroy %s for ever. If that is decided: -lose %q", inside, inside)
	}
	c.say("  closing it destroys %s, and nobody can use this address again", inside)
	ix := closeProgram(code, authority, old)
	if err := c.do(ctx, "closing the old program for good", 10_000, []solana.Instruction{ix}); err != nil {
		return err
	}
	if holder, err = c.account(ctx, code); err == nil && holder != nil {
		err = errors.New("the code is still there: run the same command again")
	}
	return err
}

func loss(tiny, ram uint64) string {
	return fmt.Sprintf("%s TINY and %s RAM", amount(tiny), amount(ram))
}

// inside reports what a deployment holds. It is an error if that can still change, or can't be told.
func inside(ctx context.Context, c *chain, p project) (string, error) {
	config, err := c.account(ctx, p.config())
	if err != nil {
		return "", err
	}
	if config == nil {
		c.say("  it was never initialized, so nothing is inside")
		return loss(0, 0), nil
	}
	if config.Owner != p.program {
		return "", errors.New("its config belongs to another program")
	}
	s, err := parseSettings(config.Data.GetBinary())
	if err != nil {
		return "", err
	}
	// The seed of its RAM may be unknown by now, but its vault says which mint it is.
	ram, err := c.account(ctx, p.ramVault())
	if err != nil {
		return "", err
	}
	if ram == nil || len(ram.Data.GetBinary()) < 32 {
		return "", errors.New("its RAM vault is missing")
	}
	mint := solana.PublicKeyFromBytes(ram.Data.GetBinary()[:32])
	ramLeft, err := readVault(ctx, c, p.ramVault(), mint, p.config())
	if err != nil {
		return "", err
	}
	tinyLeft, err := readVault(ctx, c, p.vault(), s.tiny, p.config())
	if err != nil {
		return "", err
	}
	locks, err := count(ctx, c, p.program, "Lock")
	if err != nil {
		return "", err
	}
	positions, err := count(ctx, c, p.program, "Position")
	if err != nil {
		return "", err
	}
	inside := loss(tinyLeft, ramLeft)
	c.say("  %d locks and %d positions hold %s, paused %t", locks, positions, inside, s.paused)
	if !s.paused {
		return "", errors.New("it isn't paused, so someone could still put tokens in: pause it first")
	}
	return inside, nil
}

// count counts a program's accounts of one kind, without reading them.
func count(ctx context.Context, c *chain, program solana.PublicKey, kind string) (int, error) {
	none := uint64(0)
	found, err := c.rpc.GetProgramAccountsWithOpts(ctx, program, &rpc.GetProgramAccountsOpts{
		Commitment: rpc.CommitmentConfirmed,
		DataSlice:  &rpc.DataSlice{Offset: &none, Length: &none},
		Filters:    []rpc.RPCFilter{{Memcmp: &rpc.RPCFilterMemcmp{Bytes: discriminator("account:" + kind)}}},
	})
	return len(found), err
}
