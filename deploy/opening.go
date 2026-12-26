package main

import (
	"bytes"
	"context"
	"encoding/binary"
	"errors"
	"fmt"

	"github.com/gagliardetto/solana-go"
)

// initialize makes the token, and pauses minting in the same transaction, so that nobody can mint
// before `open`. If it was done already it only reads the settings back.
func initialize(ctx context.Context, c *chain, p project, file []byte, s site) error {
	if err := mustBeThere(ctx, c, p, file); err != nil {
		return err
	}
	there, err := c.account(ctx, p.config())
	if err != nil {
		return err
	}
	if there == nil || there.Owner != p.program {
		// From here on trackers can read the site, and they read it only once.
		if err := s.ready(ctx); err != nil {
			return fmt.Errorf("the site isn't ready, so the token isn't made: %w", err)
		}
		c.say("  the site is ready")
		key := c.key.PublicKey()
		ixs := []solana.Instruction{p.initialize(key), p.setPaused(key, true)}
		if err := c.do(ctx, "initialize and pause", 400_000, ixs); err != nil {
			return err
		}
	}
	paused, err := checkState(ctx, c, p)
	if err == nil && !paused {
		c.say("  it is open: anyone can mint")
	}
	return err
}

// open ends the pause. Everything that people then rely on is checked first.
func open(ctx context.Context, c *chain, p project, file []byte, s site) error {
	if err := mustBeThere(ctx, c, p, file); err != nil {
		return err
	}
	paused, err := checkState(ctx, c, p)
	if err != nil {
		return err
	}
	if err := errors.Join(s.ready(ctx), s.serves(ctx, c.key.PublicKey())); err != nil {
		return fmt.Errorf("the site isn't ready: %w", err)
	}
	c.say("  the site is ready, and its pages and server use these addresses")
	if !paused {
		c.say("  it is open already")
		return nil
	}
	ixs := []solana.Instruction{p.setPaused(c.key.PublicKey(), false)}
	if err := c.do(ctx, "opening", 50_000, ixs); err != nil {
		return err
	}
	if paused, err = checkState(ctx, c, p); err == nil && paused {
		err = errors.New("it is still paused")
	}
	return err
}

func mustBeThere(ctx context.Context, c *chain, p project, file []byte) error {
	there, err := compareProgram(ctx, c, p.program, file)
	if err == nil && !there {
		err = errors.New("the program isn't on chain: deploy it first")
	}
	return err
}

// checkState reads back all that `initialize` made, and reports whether it is paused.
func checkState(ctx context.Context, c *chain, p project) (bool, error) {
	account, err := c.account(ctx, p.config())
	if err != nil {
		return false, err
	}
	if account == nil || account.Owner != p.program {
		return false, errors.New("the program isn't initialized")
	}
	s, err := parseSettings(account.Data.GetBinary())
	if err != nil {
		return false, err
	}
	var wrong []error
	complain := func(format string, args ...any) { wrong = append(wrong, fmt.Errorf(format, args...)) }
	if s.authority != c.key.PublicKey() {
		complain("the authority is %s, not our key", s.authority)
	}
	if s.next != nil {
		complain("%s can take over as the authority", s.next)
	}
	if s.tiny != tinyMint {
		complain("it locks %s, not TINY", s.tiny)
	}
	if s.target != firstTarget {
		complain("the target is %s RAM, not %s", amount(s.target), amount(firstTarget))
	}
	if s.cooldown != firstCooldown {
		complain("the cooldown is %s, not %s", s.cooldown, firstCooldown)
	}
	config := p.config()
	supply, err := checkMint(ctx, c, p.ramMint, &config, 6, p.ramURI)
	if err != nil {
		complain("RAM: %w", err)
	}
	if _, err := checkMint(ctx, c, p.collection(), nil, 0, p.locksURI); err != nil {
		complain("the collection: %w", err)
	}
	for _, v := range []struct {
		name         string
		vault, holds solana.PublicKey
	}{{"TINY", p.vault(), tinyMint}, {"RAM", p.ramVault(), p.ramMint}} {
		if _, err := readVault(ctx, c, v.vault, v.holds, config); err != nil {
			complain("the %s vault: %w", v.name, err)
		}
	}
	if err := errors.Join(wrong...); err != nil {
		return false, err
	}
	c.say("  authority %s\n  target %s RAM, cooldown %s, paused %t\n  RAM %s, supply %s\n  collection %s",
		s.authority, amount(s.target), s.cooldown, s.paused, p.ramMint, amount(supply), p.collection())
	return s.paused, nil
}

// checkMint checks a Token-2022 mint that nobody can freeze, and returns its supply. authority is
// nil if nobody may mint.
func checkMint(ctx context.Context, c *chain, mint solana.PublicKey, authority *solana.PublicKey, decimals byte, uri string) (uint64, error) {
	account, err := c.account(ctx, mint)
	if err != nil {
		return 0, err
	}
	if account == nil || account.Owner != solana.Token2022ProgramID {
		return 0, fmt.Errorf("there is no Token-2022 mint at %s", mint)
	}
	data := account.Data.GetBinary()
	// The fields, padding up to the size of a token account, and the kind of account: a mint.
	if len(data) < 166 || data[165] != 1 || data[45] != 1 {
		return 0, fmt.Errorf("%s isn't a mint", mint)
	}
	can := binary.LittleEndian.Uint32(data) != 0
	switch {
	case can != (authority != nil) || can && solana.PublicKeyFromBytes(data[4:36]) != *authority:
		return 0, errors.New("the wrong key can mint it")
	case binary.LittleEndian.Uint32(data[46:]) != 0:
		return 0, errors.New("it can be frozen")
	case data[44] != decimals:
		return 0, fmt.Errorf("it has %d decimals, not %d", data[44], decimals)
	case !bytes.Contains(data[166:], []byte(uri)):
		return 0, fmt.Errorf("its metadata doesn't point at %s", uri)
	}
	return binary.LittleEndian.Uint64(data[36:]), nil
}

// readVault returns how much is in a token account, which must be of this mint and owner.
func readVault(ctx context.Context, c *chain, vault, mint, owner solana.PublicKey) (uint64, error) {
	account, err := c.account(ctx, vault)
	if err != nil {
		return 0, err
	}
	if account == nil {
		return 0, fmt.Errorf("there is nothing at %s", vault)
	}
	data := account.Data.GetBinary()
	if account.Owner != solana.Token2022ProgramID || len(data) < 165 || data[108] != 1 ||
		solana.PublicKeyFromBytes(data[:32]) != mint || solana.PublicKeyFromBytes(data[32:64]) != owner {
		return 0, fmt.Errorf("%s isn't the program's account of %s", vault, mint)
	}
	return binary.LittleEndian.Uint64(data[64:]), nil
}

// amount writes base units of TINY or RAM, which both have 6 decimals, as a person does.
func amount(units uint64) string {
	return fmt.Sprintf("%d.%06d", units/1_000_000, units%1_000_000)
}
