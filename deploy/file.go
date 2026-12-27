package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"errors"
)

// codeHash is the hash that solana-verify, and so every explorer, gives a program: without
// the zeros at the end, because the chain keeps room to grow there.
func codeHash(code []byte) string {
	sum := sha256.Sum256(bytes.TrimRight(code, "\x00"))
	return hex.EncodeToString(sum[:])
}

// canMove is whether a program can move stakes. It writes the name of every instruction into its log.
func canMove(code []byte) bool { return bytes.Contains(code, []byte("Instruction: MoveStake")) }

// programVersion is the SBPF version of a program file. It is in the flags of its header.
func programVersion(file []byte) (uint32, error) {
	const flags = 48
	if len(file) < flags+4 || !bytes.HasPrefix(file, []byte("\x7fELF\x02\x01")) {
		return 0, errors.New("this is not a program file")
	}
	return binary.LittleEndian.Uint32(file[flags:]), nil
}
