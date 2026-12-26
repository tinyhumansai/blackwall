package main

import (
	"bytes"
	"context"
	"encoding/binary"
	"errors"
	"fmt"

	"github.com/gagliardetto/solana-go"
	"github.com/gagliardetto/solana-go/programs/system"
	"github.com/gagliardetto/solana-go/rpc"
)

var errClosed = errors.New("the program at this address was closed, and the loader never lets it be used again")

// deployProgram makes the program from the complete buffer and compares the chain with the
// file. If the program is already there it only compares.
func deployProgram(ctx context.Context, c *chain, program solana.PrivateKey, file []byte) error {
	id := program.PublicKey()
	there, err := compareProgram(ctx, c, id, file)
	if err != nil || there {
		return err
	}
	code, err := codeAddress(id)
	if err != nil {
		return err
	}
	buffer, err := bufferAddress(c.key.PublicKey(), file)
	if err != nil {
		return err
	}
	missing, err := upload{chain: c}.missing(ctx, buffer, file)
	if err != nil {
		return err
	}
	if len(missing) != 0 {
		return errors.New("the buffer isn't complete: upload it first")
	}
	ixs, err := createProgram(ctx, c, id)
	if err != nil {
		return err
	}
	ixs = append(ixs, deployBuffer(c.key.PublicKey(), code, id, buffer, len(file)))
	if err := c.do(ctx, "deploying the program", 100_000, ixs, program); err != nil {
		return err
	}
	there, err = compareProgram(ctx, c, id, file)
	if err == nil && !there {
		err = errors.New("the program isn't there yet: run the same command again")
	}
	if err != nil {
		return err
	}
	return waitForProgram(ctx, c, code)
}

// waitForProgram waits until the program can be called: not in the slot it was deployed in.
func waitForProgram(ctx context.Context, c *chain, code solana.PublicKey) error {
	holder, err := c.account(ctx, code)
	if err != nil {
		return err
	}
	if holder == nil || len(holder.Data.GetBinary()) < codeHeader {
		return errClosed
	}
	deployed := binary.LittleEndian.Uint64(holder.Data.GetBinary()[4:])
	for {
		now, err := c.rpc.GetSlot(ctx, rpc.CommitmentConfirmed)
		if err != nil || now >= deployed+2 {
			return err
		}
		if err := sleep(ctx, c.poll); err != nil {
			return err
		}
	}
}

// createProgram makes the program's own account. Not with CreateAccount: the address is
// public before it is used, and that fails if anyone has sent SOL to it.
func createProgram(ctx context.Context, c *chain, id solana.PublicKey) ([]solana.Instruction, error) {
	ixs, err := topUp(ctx, c, id, programSize)
	if err != nil {
		return nil, err
	}
	return append(ixs,
		system.NewAllocateInstruction(programSize, id).Build(),
		system.NewAssignInstruction(loader, id).Build(),
	), nil
}

// compareProgram reports whether the program is there. It is an error if it is there but
// isn't exactly the file, or can't be upgraded by our key.
func compareProgram(ctx context.Context, c *chain, id solana.PublicKey, file []byte) (bool, error) {
	account, err := c.account(ctx, id)
	if err != nil || account == nil || account.Owner == solana.SystemProgramID {
		return false, err
	}
	if account.Owner != loader {
		return false, errors.New("another kind of account is at the program's address")
	}
	address, err := codeAddress(id)
	if err != nil {
		return false, err
	}
	holder, err := c.account(ctx, address)
	if err != nil {
		return false, err
	}
	if holder == nil || holder.Owner != loader {
		return false, errClosed
	}
	code, authority, err := programCode(holder.Data.GetBinary())
	if err != nil {
		return false, err
	}
	// Room to grow is filled with zeros.
	if len(code) < len(file) || !bytes.Equal(code[:len(file)], file) || len(bytes.Trim(code[len(file):], "\x00")) != 0 {
		return false, fmt.Errorf("the program on chain (sha256 %s) is not our file (%s). This tool never replaces one", codeHash(code), codeHash(file))
	}
	if authority != c.key.PublicKey() {
		return false, fmt.Errorf("the program on chain is ours, but %s can upgrade it", authority)
	}
	c.say("  the program on chain is our file, byte for byte")
	return true, nil
}
