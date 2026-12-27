package main

import (
	"context"
	"errors"
	"fmt"

	"github.com/gagliardetto/solana-go"
)

func (w *work) pause(ctx context.Context) error   { return w.setPause(ctx, true) }
func (w *work) unpause(ctx context.Context) error { return w.setPause(ctx, false) }

// setPause stops or allows minting, staking and moves. It needs no build and no site, so that nothing
// holds it up. The program lets burn_ram, unlock, unstake and withdraw through either way.
func (w *work) setPause(ctx context.Context, want bool) error {
	now, err := w.settings(ctx)
	if err != nil {
		return err
	}
	if now.authority != w.key {
		return fmt.Errorf("only the authority %s can do that", now.authority)
	}
	if now.paused == want {
		w.say("  paused is %t already", want)
		return nil
	}
	what := "ending the pause"
	if want {
		what = "pausing"
	}
	if err := w.do(ctx, what, 50_000, []solana.Instruction{w.project.setPaused(w.key, want)}); err != nil {
		return err
	}
	if now, err = w.settings(ctx); err == nil && now.paused != want {
		err = errors.New("it isn't done yet: run the same command again")
	}
	if err == nil {
		w.say("  paused is %t now", want)
	}
	return err
}

func (w *work) settings(ctx context.Context) (settings, error) {
	there, err := w.account(ctx, w.project.config())
	if err != nil {
		return settings{}, err
	}
	if there == nil || there.Owner != w.project.program {
		return settings{}, errors.New("the program isn't initialized")
	}
	return parseSettings(there.Data.GetBinary())
}
