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
	// nextSeed names the buffer for an interface that replaces another.
	nextSeed = append([]byte("idl_next"), make([]byte, 8)...)
	// idlKind is UTF-8, compressed with zlib, JSON, and all of it in the account.
	idlKind = []byte{1, 2, 1, 0}
)

func idlAddress(program solana.PublicKey) solana.PublicKey     { return kept(program, idlSeed) }
func nextIDLAddress(program solana.PublicKey) solana.PublicKey { return kept(program, nextSeed) }

func kept(program solana.PublicKey, seed []byte) solana.PublicKey {
	address, _, err := solana.FindProgramAddress([][]byte{program[:], seed}, metadata)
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
// with what is missing. Another interface stays until the new one is complete.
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
	p := publisher{c, program, code}
	address := idlAddress(program)
	there, err := c.account(ctx, address)
	if err != nil {
		return err
	}
	if there == nil || there.Owner != metadata || len(there.Data.GetBinary()) < idlHeader || there.Data.GetBinary()[idlState] != 2 {
		if err := p.fill(ctx, address, idlSeed, packed.Bytes()); err != nil {
			return err
		}
		if err := p.send(ctx, "publishing the interface", p.made(address, append(append([]byte{1}, idlSeed...), idlKind...))); err != nil {
			return err
		}
	} else if has, err := readIDL(there.Data.GetBinary()); err != nil {
		return fmt.Errorf("something else is published at %s: %w", address, err)
	} else if !bytes.Equal(has, file) {
		next := nextIDLAddress(program)
		if err := p.fill(ctx, next, nextSeed, packed.Bytes()); err != nil {
			return err
		}
		ixs, err := topUp(ctx, c, address, idlHeader+packed.Len())
		if err != nil {
			return err
		}
		key := c.key.PublicKey()
		replace := solana.NewInstruction(metadata, solana.AccountMetaSlice{
			solana.Meta(address).WRITE(), solana.Meta(key).SIGNER(), solana.Meta(next), solana.Meta(program), solana.Meta(code),
		}, append([]byte{3}, idlKind...))
		if err := p.send(ctx, "replacing the interface", append(ixs, replace, p.close(next))...); err != nil {
			return err
		}
	}
	if there, err = c.account(ctx, address); err != nil {
		return err
	}
	if there == nil {
		return errors.New("the interface isn't there yet: run the same command again")
	}
	if has, err := readIDL(there.Data.GetBinary()); err != nil || !bytes.Equal(has, file) {
		return fmt.Errorf("the interface at %s isn't ours (%v): run the same command again", address, err)
	}
	c.say("  the interface is published: %s", address)
	return nil
}

// publisher writes interfaces for one program, whose code is at this address.
type publisher struct {
	*chain
	program, code solana.PublicKey
}

func (p publisher) send(ctx context.Context, what string, ixs ...solana.Instruction) error {
	return p.do(ctx, what, 50_000, ixs)
}

func (p publisher) made(address solana.PublicKey, data []byte) solana.Instruction {
	return solana.NewInstruction(metadata, solana.AccountMetaSlice{
		solana.Meta(address).WRITE(), solana.Meta(p.key.PublicKey()).SIGNER(), solana.Meta(p.program), solana.Meta(p.code),
		solana.Meta(solana.SystemProgramID),
	}, data)
}

// close deletes a buffer and gets its SOL back.
func (p publisher) close(buffer solana.PublicKey) solana.Instruction {
	key := p.key.PublicKey()
	return solana.NewInstruction(metadata, solana.AccountMetaSlice{
		solana.Meta(buffer).WRITE(), solana.Meta(key).SIGNER(), solana.Meta(p.program), solana.Meta(p.code), solana.Meta(key).WRITE(),
	}, []byte{6})
}

// fill writes a compressed interface to the buffer with this seed, or what is missing of it.
func (p publisher) fill(ctx context.Context, address solana.PublicKey, seed, packed []byte) error {
	for {
		there, err := p.account(ctx, address)
		if err != nil {
			return err
		}
		// The rent for all of it is paid at once, unless the tool changed since.
		ixs, err := topUp(ctx, p.chain, address, idlHeader+len(packed))
		if err != nil {
			return err
		}
		if there == nil || there.Owner != metadata {
			if err := p.send(ctx, "making room for the interface", append(ixs, p.made(address, append([]byte{7}, seed...)))...); err != nil {
				return err
			}
			continue
		}
		data := there.Data.GetBinary()
		if len(data) < idlHeader || data[idlState] != 1 {
			return fmt.Errorf("%s isn't a buffer for the interface", address)
		}
		has := data[idlHeader:]
		if len(has) > len(packed) {
			if err := p.send(ctx, "throwing away the start of another, longer interface", p.close(address)); err != nil {
				return err
			}
			continue
		}
		at := same(has, packed)
		if at == len(packed) {
			return nil
		}
		write := solana.NewInstruction(metadata, solana.AccountMetaSlice{
			solana.Meta(address).WRITE(), solana.Meta(p.key.PublicKey()).SIGNER(),
			solana.Meta(metadata), // Stands for no other account to copy from.
		}, append(binary.LittleEndian.AppendUint32([]byte{0}, uint32(at)), packed[at:min(at+idlChunk, len(packed))]...))
		if err := p.send(ctx, fmt.Sprintf("the interface, from byte %d of %d", at, len(packed)), append(ixs, write)...); err != nil {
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
