package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"errors"
	"time"

	"github.com/gagliardetto/solana-go"
)

// What the program starts with, and must still have when it opens.
const (
	firstTarget   = 100_000_000 // 100 RAM
	firstCooldown = 7 * 24 * time.Hour
)

// configSize is the size of the config account: every field, with room for a proposed authority.
const configSize = 8 + 32 + 33 + 32 + 4*8 + 3

// settings is what the config account says.
type settings struct {
	authority solana.PublicKey
	// next is the wallet that was proposed as the authority, if any.
	next           *solana.PublicKey
	tiny           solana.PublicKey
	cooldown       time.Duration
	staked, target uint64
	paused         bool
}

func parseSettings(data []byte) (settings, error) {
	var s settings
	if len(data) != configSize || !bytes.Equal(data[:8], discriminator("account:Config")) || data[40] > 1 {
		return s, errors.New("the config account doesn't look like this program's")
	}
	take := func(n int) []byte {
		part := data[:n]
		data = data[n:]
		return part
	}
	take(8)
	s.authority = solana.PublicKeyFromBytes(take(32))
	// Without a proposed authority its 32 bytes aren't there, and all that follows moves up.
	if take(1)[0] == 1 {
		next := solana.PublicKeyFromBytes(take(32))
		s.next = &next
	}
	s.tiny = solana.PublicKeyFromBytes(take(32))
	s.cooldown = time.Duration(binary.LittleEndian.Uint64(take(8))) * time.Second
	s.staked = binary.LittleEndian.Uint64(take(8))
	s.target = binary.LittleEndian.Uint64(take(8))
	take(8) // When the target was set.
	s.paused = take(1)[0] != 0
	return s, nil
}

// discriminator is how Anchor starts an instruction ("global:name") or account ("account:Name").
func discriminator(name string) []byte {
	sum := sha256.Sum256([]byte(name))
	return sum[:8:8]
}

// initialize is the instruction that makes RAM, the collection and the vaults. It is ours alone:
// the program checks that the upgrade authority signs.
func (p project) initialize(authority solana.PublicKey) solana.Instruction {
	code, err := codeAddress(p.program)
	if err != nil {
		panic(err) // Every program has one.
	}
	data := binary.LittleEndian.AppendUint64(discriminator("global:initialize"), uint64(firstCooldown/time.Second))
	return solana.NewInstruction(p.program, solana.AccountMetaSlice{
		solana.Meta(authority).WRITE().SIGNER(),
		solana.Meta(p.config()).WRITE(),
		solana.Meta(tinyMint),
		solana.Meta(p.vault()).WRITE(),
		solana.Meta(p.ramMint).WRITE(),
		solana.Meta(p.ramVault()).WRITE(),
		solana.Meta(p.collection()).WRITE(),
		solana.Meta(p.program),
		solana.Meta(code),
		solana.Meta(solana.Token2022ProgramID), // TINY's
		solana.Meta(solana.Token2022ProgramID), // RAM's
		solana.Meta(solana.SystemProgramID),
	}, binary.LittleEndian.AppendUint64(data, firstTarget))
}

func (p project) setPaused(authority solana.PublicKey, paused bool) solana.Instruction {
	value := byte(0)
	if paused {
		value = 1
	}
	return solana.NewInstruction(p.program, solana.AccountMetaSlice{
		solana.Meta(authority).SIGNER(),
		solana.Meta(p.config()).WRITE(),
	}, append(discriminator("global:set_paused"), value))
}
