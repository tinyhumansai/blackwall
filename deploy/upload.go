package main

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"time"

	"github.com/gagliardetto/solana-go"
	"github.com/gagliardetto/solana-go/programs/system"
	"github.com/gagliardetto/solana-go/rpc"
)

const (
	// chunk is how much of the file one transaction carries. A transaction holds 1232 bytes.
	chunk = 900
	// writeUnits is the compute limit of one write.
	writeUnits = 10_000
	// maxIdle is how many rounds without progress end an upload.
	maxIdle = 5
	// freshHash is how long one blockhash is used. It lasts about a minute.
	freshHash = 20 * time.Second
)

// upload writes a program file to a buffer. It can be stopped at any time: the next run
// reads the buffer and sends only what is missing.
type upload struct {
	chain *chain
	// between is the wait between two rounds, so that what was sent can land.
	between time.Duration
	// onError is the wait after a part that the server didn't take.
	onError time.Duration
}

// run returns the address of the complete buffer.
func (u upload) run(ctx context.Context, file []byte) (solana.PublicKey, error) {
	c := u.chain
	buffer, err := bufferAddress(c.key.PublicKey(), file)
	if err != nil {
		return buffer, err
	}
	c.say("  buffer %s", buffer)
	if err := u.create(ctx, buffer, file); err != nil {
		return buffer, err
	}
	fewest, idle := len(file)+1, 0
	for {
		missing, err := u.missing(ctx, buffer, file)
		if err != nil {
			return buffer, err
		}
		c.say("  %d of %d parts are missing", len(missing), (len(file)+chunk-1)/chunk)
		if len(missing) == 0 {
			return buffer, nil
		}
		if len(missing) < fewest {
			fewest, idle = len(missing), 0
		} else if idle++; idle >= maxIdle {
			return buffer, fmt.Errorf("no progress in %d rounds. Nothing is lost: run the same command later", idle)
		}
		if err := c.allow(); err != nil {
			return buffer, err
		}
		if err := u.round(ctx, buffer, file, missing); err != nil {
			return buffer, err
		}
		if err := sleep(ctx, u.between); err != nil {
			return buffer, err
		}
	}
}

// create makes the buffer if there is none.
func (u upload) create(ctx context.Context, buffer solana.PublicKey, file []byte) error {
	c := u.chain
	found, err := c.account(ctx, buffer)
	if err != nil {
		return err
	}
	if found != nil && found.Owner != solana.SystemProgramID {
		return nil // missing checks that it is ours.
	}
	size := bufferHeader + len(file)
	rent, err := c.rent(ctx, size)
	if err != nil {
		return err
	}
	key := c.key.PublicKey()
	var ixs []solana.Instruction
	// Not CreateAccountWithSeed: it fails if anyone has sent SOL to the address.
	if found == nil || found.Lamports < rent {
		if found != nil {
			rent -= found.Lamports
		}
		ixs = append(ixs, system.NewTransferInstruction(rent, key, buffer).Build())
	}
	ixs = append(ixs,
		system.NewAllocateWithSeedInstruction(key, bufferSeed(file), uint64(size), loader, buffer, key).Build(),
		initializeBuffer(buffer, key))
	return c.do(ctx, "making the buffer", 20_000, ixs)
}

// missing lists where the parts start that the buffer lacks.
func (u upload) missing(ctx context.Context, buffer solana.PublicKey, file []byte) ([]int, error) {
	found, err := u.chain.account(ctx, buffer)
	if err != nil {
		return nil, err
	}
	if found == nil || found.Owner != loader {
		return nil, errors.New("the buffer isn't there, or isn't the loader's")
	}
	code, err := bufferCode(found.Data.GetBinary(), u.chain.key.PublicKey(), len(file))
	if err != nil {
		return nil, err
	}
	var missing []int
	for at := 0; at < len(file); at += chunk {
		end := min(at+chunk, len(file))
		if !bytes.Equal(code[at:end], file[at:end]) {
			missing = append(missing, at)
		}
	}
	return missing, nil
}

// round sends every missing part once. A part that gets lost is for the next round.
func (u upload) round(ctx context.Context, buffer solana.PublicKey, file []byte, missing []int) error {
	c := u.chain
	var recent solana.Hash
	var taken time.Time
	var last error
	failed := 0
	for _, at := range missing {
		if time.Since(taken) > freshHash {
			got, err := c.rpc.GetLatestBlockhash(ctx, rpc.CommitmentConfirmed)
			if err != nil {
				return err
			}
			recent, taken = got.Value.Blockhash, time.Now()
		}
		part := file[at:min(at+chunk, len(file))]
		tx, err := c.signWith(recent, writeUnits, []solana.Instruction{writeBuffer(buffer, c.key.PublicKey(), at, part)})
		if err != nil {
			return err
		}
		_, err = c.rpc.SendTransactionWithOpts(ctx, tx, rpc.TransactionOpts{SkipPreflight: true})
		if errors.Is(err, errRefused) || ctx.Err() != nil {
			return errors.Join(err, ctx.Err())
		}
		if err != nil {
			failed, last = failed+1, err
			if err := sleep(ctx, u.onError); err != nil {
				return err
			}
		}
	}
	if failed > 0 {
		c.say("  the server didn't take %d parts: %v", failed, last)
	}
	return nil
}
