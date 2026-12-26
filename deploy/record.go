package main

import (
	"bytes"
	"context"
	"encoding/binary"
	"errors"
	"slices"

	"github.com/gagliardetto/solana-go"
)

// verifier is OtterSec's program that keeps the public records of how programs were built.
// Explorers believe the one that the upgrade authority signed.
var verifier = solana.MustPublicKeyFromBase58("verifycLy8mB96wd9wqq3WDXQwM4oU6r42Th37Db9fC")

// record says how anyone can build the program that is on chain.
type record struct {
	url, commit string
	args        []string
	// slot is when the program was deployed.
	slot uint64
}

func recordAddress(signer, program solana.PublicKey) solana.PublicKey {
	address, _, err := solana.FindProgramAddress([][]byte{[]byte("otter_verify"), signer[:], program[:]}, verifier)
	if err != nil {
		panic(err) // Nobody finds seeds without an address.
	}
	return address
}

func (r record) encode() []byte {
	text := func(data []byte, s string) []byte {
		return append(binary.LittleEndian.AppendUint32(data, uint32(len(s))), s...)
	}
	data := text(text(text(nil, verifyVersion), r.url), r.commit)
	data = binary.LittleEndian.AppendUint32(data, uint32(len(r.args)))
	for _, arg := range r.args {
		data = text(data, arg)
	}
	return binary.LittleEndian.AppendUint64(data, r.slot)
}

func parseRecord(data []byte) (record, error) {
	var r record
	const header = 8 + 32 + 32
	if len(data) < header || !bytes.Equal(data[:8], discriminator("account:BuildParams")) {
		return r, errors.New("this is not a record of a build")
	}
	data = data[header:]
	short := false
	take := func(n uint64) []byte {
		if short = short || n > uint64(len(data)); short {
			return make([]byte, 8)
		}
		part := data[:n]
		data = data[n:]
		return part
	}
	text := func() string { return string(take(uint64(binary.LittleEndian.Uint32(take(4))))) }
	text() // The version of solana-verify that wrote it.
	r.url, r.commit = text(), text()
	for range binary.LittleEndian.Uint32(take(4)) {
		if short {
			break
		}
		r.args = append(r.args, text())
	}
	r.slot = binary.LittleEndian.Uint64(take(8))
	take(1) // The bump.
	if short {
		return r, errors.New("the record of the build is cut off")
	}
	return r, nil
}

// writeRecord puts on chain that this commit, built with verifyArgs, gives the program. It does
// nothing if the chain says so already.
func writeRecord(ctx context.Context, c *chain, program solana.PublicKey, url, commit string) error {
	code, err := codeAddress(program)
	if err != nil {
		return err
	}
	holder, err := c.account(ctx, code)
	if err != nil {
		return err
	}
	if holder == nil || len(holder.Data.GetBinary()) < codeHeader {
		return errors.New("the program isn't on chain: deploy it first")
	}
	want := record{url, commit, verifyArgs, binary.LittleEndian.Uint64(holder.Data.GetBinary()[4:])}

	key := c.key.PublicKey()
	address := recordAddress(key, program)
	there, err := c.account(ctx, address)
	if err != nil {
		return err
	}
	method := "initialize"
	if there != nil && there.Owner == verifier {
		has, err := parseRecord(there.Data.GetBinary())
		if err == nil && has.url == want.url && has.commit == want.commit && slices.Equal(has.args, want.args) && has.slot == want.slot {
			c.say("  the record of the build is on chain: %s", address)
			return nil
		}
		method = "update"
	}
	ix := solana.NewInstruction(verifier, solana.AccountMetaSlice{
		solana.Meta(address).WRITE(),
		solana.Meta(key).WRITE().SIGNER(),
		solana.Meta(program),
		solana.Meta(solana.SystemProgramID),
	}, append(discriminator("global:"+method), want.encode()...))
	if err := c.do(ctx, "recording the build", 100_000, []solana.Instruction{ix}); err != nil {
		return err
	}
	c.say("  the record of the build is %s: %s at %s", address, url, commit)
	return nil
}
