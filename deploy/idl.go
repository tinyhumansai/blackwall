package main

import (
	"bytes"
	"compress/zlib"
	"context"
	"encoding/binary"
	"errors"
	"fmt"
	"io"

	"github.com/gagliardetto/solana-go"
	"github.com/gagliardetto/solana-go/programs/system"
)

// metadata is the program where Anchor and the explorers look for a program's interface. Anchor's
// own command would put the RPC address in a list of processes, and run code from npm with our key.
var metadata = solana.MustPublicKeyFromBase58("ProgM6JCCvbYkfKqJYHePx4xxSUSqJp7rh8Lyv7nk7S")

const (
	// idlHeader is what comes before the interface in its account.
	idlHeader = 96
	// idlState, idlForm and idlSize are places in the header: buffer or done, how the interface is
	// written, and its size.
	idlState, idlForm, idlSize = 0, 83, 87
	// idlChunk is how much of the interface one transaction carries.
	idlChunk = 900
)

var (
	idlSeed = append([]byte("idl"), make([]byte, 13)...)
	// idlKind is UTF-8, compressed with zlib, JSON, and all of it in the account.
	idlKind = []byte{1, 2, 1, 0}
)

func idlAddress(program solana.PublicKey) solana.PublicKey {
	address, _, err := solana.FindProgramAddress([][]byte{program[:], idlSeed}, metadata)
	if err != nil {
		panic(err) // Nobody finds seeds without an address.
	}
	return address
}

// readIDL returns the interface in a finished account.
func readIDL(data []byte) ([]byte, error) {
	if len(data) < idlHeader || data[idlState] != 2 || !bytes.Equal(data[idlForm:idlSize], idlKind) {
		return nil, errors.New("this is not a published interface")
	}
	size := uint64(binary.LittleEndian.Uint32(data[idlSize:]))
	if size > uint64(len(data)-idlHeader) {
		return nil, errors.New("the published interface is cut off")
	}
	r, err := zlib.NewReader(bytes.NewReader(data[idlHeader : idlHeader+size]))
	if err != nil {
		return nil, err
	}
	return io.ReadAll(io.LimitReader(r, 10<<20))
}

// publishIDL puts the interface where explorers read it. It can be stopped at any time, and goes on
// with what is missing. It never replaces another interface.
func publishIDL(ctx context.Context, c *chain, program solana.PublicKey, file []byte) error {
	var packed bytes.Buffer
	w := zlib.NewWriter(&packed)
	_, err := w.Write(file)
	if err := errors.Join(err, w.Close()); err != nil {
		return err
	}
	code, err := codeAddress(program)
	if err != nil {
		return err
	}
	key, address := c.key.PublicKey(), idlAddress(program)
	send := func(what string, ixs ...solana.Instruction) error { return c.do(ctx, what, 50_000, ixs) }
	made := func(data []byte) solana.Instruction {
		return solana.NewInstruction(metadata, solana.AccountMetaSlice{
			solana.Meta(address).WRITE(), solana.Meta(key).SIGNER(), solana.Meta(program), solana.Meta(code),
			solana.Meta(solana.SystemProgramID),
		}, data)
	}

	there, err := c.account(ctx, address)
	if err != nil {
		return err
	}
	if there == nil || there.Owner != metadata {
		ixs, err := topUp(ctx, c, address, idlHeader+packed.Len())
		if err != nil {
			return err
		}
		if err := send("making room for the interface", append(ixs, made(append([]byte{7}, idlSeed...)))...); err != nil {
			return err
		}
	}
	for {
		there, err := c.account(ctx, address)
		if err != nil {
			return err
		}
		if there == nil || there.Owner != metadata || len(there.Data.GetBinary()) < idlHeader {
			return errors.New("there is no room for the interface yet: run the same command again")
		}
		data := there.Data.GetBinary()
		if data[idlState] == 2 {
			if has, err := readIDL(data); err != nil || !bytes.Equal(has, file) {
				return fmt.Errorf("another interface is published at %s (%v). This tool doesn't replace it", address, err)
			}
			c.say("  the interface is published: %s", address)
			return nil
		}
		has := data[idlHeader:]
		if len(has) > packed.Len() {
			return fmt.Errorf("%s holds the start of another, longer interface", address)
		}
		at := same(has, packed.Bytes())
		if at == packed.Len() {
			err = send("publishing the interface", made(append(append([]byte{1}, idlSeed...), idlKind...)))
		} else {
			part := packed.Bytes()[at:min(at+idlChunk, packed.Len())]
			write := solana.NewInstruction(metadata, solana.AccountMetaSlice{
				solana.Meta(address).WRITE(), solana.Meta(key).SIGNER(),
				solana.Meta(metadata), // Stands for no other account to copy from.
			}, append(binary.LittleEndian.AppendUint32([]byte{0}, uint32(at)), part...))
			// The rent was paid for all of it, unless the tool changed since.
			ixs, topErr := topUp(ctx, c, address, idlHeader+packed.Len())
			if topErr != nil {
				return topErr
			}
			err = send(fmt.Sprintf("the interface, from byte %d of %d", at, packed.Len()), append(ixs, write)...)
		}
		if err != nil {
			return err
		}
	}
}

// same counts the bytes at the start that a and b share.
func same(a, b []byte) int {
	n := 0
	for n < len(a) && n < len(b) && a[n] == b[n] {
		n++
	}
	return n
}

// topUp pays what an address lacks to hold an account of this size.
func topUp(ctx context.Context, c *chain, to solana.PublicKey, size int) ([]solana.Instruction, error) {
	rent, err := c.rent(ctx, size)
	if err != nil {
		return nil, err
	}
	has, err := c.lamports(ctx, to)
	if err != nil || has >= rent {
		return nil, err
	}
	return []solana.Instruction{system.NewTransferInstruction(rent-has, c.key.PublicKey(), to).Build()}, nil
}
