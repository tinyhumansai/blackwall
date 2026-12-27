package main

import (
	"context"
	"errors"
	"fmt"
	"io"
	"strings"
	"time"

	"github.com/gagliardetto/solana-go"
	computebudget "github.com/gagliardetto/solana-go/programs/compute-budget"
	"github.com/gagliardetto/solana-go/rpc"
)

var (
	// errDryRun ends a run where something would have to be sent to go on.
	errDryRun = errors.New("dry run: nothing was sent")
	// errExpired means that a transaction can no longer land, so it is safe to repeat.
	errExpired = errors.New("the transaction expired without being done. Run the same command again")
)

// chain reads the cluster and sends to it, signed by the deployer's key.
type chain struct {
	rpc *rpc.Client
	key solana.PrivateKey
	// price is the priority fee, in millionths of a lamport per compute unit.
	price uint64
	// sending is false in a dry run.
	sending bool
	out     io.Writer
	// confirm makes the person type the program's address. It is asked before the first
	// transaction of a run, and set to nil once it was answered.
	confirm func() error
	// note writes a signature down before it is sent, so that it can always be looked up.
	note func(what string, signature solana.Signature) error
	// poll is the time between two looks at a transaction, resend between two sendings.
	poll, resend time.Duration
}

func (c *chain) say(format string, args ...any) { fmt.Fprintf(c.out, format+"\n", args...) }

// allow must be called before anything is sent.
func (c *chain) allow() error {
	if !c.sending {
		return errDryRun
	}
	if c.confirm != nil {
		if err := c.confirm(); err != nil {
			return err
		}
		c.confirm = nil
	}
	return nil
}

// do simulates one transaction, sends it, and waits until it is confirmed. what names it for
// people, and units is its compute limit.
func (c *chain) do(ctx context.Context, what string, units uint32, ixs []solana.Instruction, signers ...solana.PrivateKey) error {
	// Without a signature: whoever runs the RPC server could send a transaction that has one.
	recent, err := c.rpc.GetLatestBlockhash(ctx, rpc.CommitmentConfirmed)
	if err != nil {
		return err
	}
	tx, err := c.unsigned(recent.Value.Blockhash, units, ixs)
	if err != nil {
		return err
	}
	tx.Signatures = make([]solana.Signature, tx.Message.Header.NumRequiredSignatures)
	if err := c.simulate(ctx, what, tx); err != nil {
		return err
	}
	if err := c.allow(); err != nil {
		return err
	}
	// Typing the address takes time, and a blockhash lasts about a minute, so this one is new.
	tx, last, err := c.sign(ctx, units, ixs, signers...)
	if err != nil {
		return err
	}
	if c.note != nil {
		if err := c.note(what, tx.Signatures[0]); err != nil {
			return err
		}
	}
	return c.land(ctx, what, tx, last)
}

// sign makes a transaction that is valid until the block height it returns.
func (c *chain) sign(ctx context.Context, units uint32, ixs []solana.Instruction, signers ...solana.PrivateKey) (*solana.Transaction, uint64, error) {
	recent, err := c.rpc.GetLatestBlockhash(ctx, rpc.CommitmentConfirmed)
	if err != nil {
		return nil, 0, err
	}
	tx, err := c.signWith(recent.Value.Blockhash, units, ixs, signers...)
	return tx, recent.Value.LastValidBlockHeight, err
}

func (c *chain) unsigned(recent solana.Hash, units uint32, ixs []solana.Instruction) (*solana.Transaction, error) {
	all := append([]solana.Instruction{
		computebudget.NewSetComputeUnitLimitInstruction(units).Build(),
		computebudget.NewSetComputeUnitPriceInstruction(c.price).Build(),
	}, ixs...)
	return solana.NewTransaction(all, recent, solana.TransactionPayer(c.key.PublicKey()))
}

func (c *chain) signWith(recent solana.Hash, units uint32, ixs []solana.Instruction, signers ...solana.PrivateKey) (*solana.Transaction, error) {
	tx, err := c.unsigned(recent, units, ixs)
	if err != nil {
		return nil, err
	}
	signers = append(signers, c.key)
	_, err = tx.Sign(func(key solana.PublicKey) *solana.PrivateKey {
		for i := range signers {
			if signers[i].PublicKey() == key {
				return &signers[i]
			}
		}
		return nil
	})
	return tx, err
}

func (c *chain) simulate(ctx context.Context, what string, tx *solana.Transaction) error {
	got, err := c.rpc.SimulateTransactionWithOpts(ctx, tx, &rpc.SimulateTransactionOpts{SigVerify: false, Commitment: rpc.CommitmentConfirmed})
	if err != nil {
		return err
	}
	if got.Value.Err != nil {
		return fmt.Errorf("%s would fail: %v\n%s", what, got.Value.Err, strings.Join(got.Value.Logs, "\n"))
	}
	c.say("  %s: the simulation works", what)
	return nil
}

// land sends the same signed transaction until it is confirmed or can't be any more. It
// never signs a second one, which could do the thing twice.
func (c *chain) land(ctx context.Context, what string, tx *solana.Transaction, last uint64) error {
	signature := tx.Signatures[0]
	unsure := func(err error) error {
		return fmt.Errorf("%w. It isn't known whether %s (%s) was done: look before you go on", err, what, signature)
	}
	var sent time.Time
	for {
		if time.Since(sent) >= c.resend {
			_, err := c.rpc.SendTransactionWithOpts(ctx, tx, rpc.TransactionOpts{SkipPreflight: true})
			if errors.Is(err, errRefused) || ctx.Err() != nil {
				return unsure(errors.Join(err, ctx.Err()))
			}
			sent = time.Now()
		}
		if err := sleep(ctx, c.poll); err != nil {
			return unsure(err)
		}
		height, err := c.rpc.GetBlockHeight(ctx, rpc.CommitmentConfirmed)
		if errors.Is(err, errRefused) {
			return unsure(err)
		}
		expired := err == nil && height > last
		// The status is read after the height, so nothing can land in between unseen.
		done, err := c.status(ctx, signature, expired)
		if errors.Is(err, errRefused) {
			return unsure(err)
		}
		var failed failure
		if errors.As(err, &failed) {
			return fmt.Errorf("%s failed on chain (%s): %w", what, signature, err)
		}
		if done {
			c.say("  %s: done, %s", what, signature)
			return nil
		}
		if expired && err == nil {
			return fmt.Errorf("%s (%s): %w", what, signature, errExpired)
		}
	}
}

// failure is what the chain says about a transaction that failed.
type failure struct{ reason any }

func (f failure) Error() string { return fmt.Sprint(f.reason) }

func (c *chain) status(ctx context.Context, signature solana.Signature, history bool) (bool, error) {
	got, err := c.rpc.GetSignatureStatuses(ctx, history, signature)
	if err != nil {
		return false, err
	}
	if len(got.Value) != 1 || got.Value[0] == nil {
		return false, nil
	}
	if got.Value[0].Err != nil {
		return false, failure{got.Value[0].Err}
	}
	return got.Value[0].ConfirmationStatus != rpc.ConfirmationStatusProcessed, nil
}

// account reads an account. It is nil if there is none.
func (c *chain) account(ctx context.Context, key solana.PublicKey) (*rpc.Account, error) {
	got, err := c.rpc.GetAccountInfoWithOpts(ctx, key, &rpc.GetAccountInfoOpts{Commitment: rpc.CommitmentConfirmed})
	if errors.Is(err, rpc.ErrNotFound) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	return got.Value, nil
}

func (c *chain) rent(ctx context.Context, size int) (uint64, error) {
	return c.rpc.GetMinimumBalanceForRentExemption(ctx, uint64(size), rpc.CommitmentConfirmed)
}

// lamports is what is on an address now, or 0.
func (c *chain) lamports(ctx context.Context, key solana.PublicKey) (uint64, error) {
	got, err := c.rpc.GetBalance(ctx, key, rpc.CommitmentConfirmed)
	if err != nil {
		return 0, err
	}
	return got.Value, nil
}
