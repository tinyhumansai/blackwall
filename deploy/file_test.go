package main

import (
	"encoding/hex"
	"testing"
)

// solana-verify hashes a program without the zeros at its end, so ours has to match that.
func TestTheHashIsTheOneOfSolanaVerify(t *testing.T) {
	const abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
	for _, code := range []string{"abc", "abc\x00\x00\x00"} {
		if got := codeHash([]byte(code)); got != abc {
			t.Errorf("%q gives %s", code, got)
		}
	}
	const zeroInside = "a\x00b"
	if codeHash([]byte(zeroInside)) == codeHash([]byte("ab")) {
		t.Error("zeros inside don't count")
	}
}

func TestItKnowsTheVersionOfAProgramFile(t *testing.T) {
	header, _ := hex.DecodeString("7f454c46020101000000000000000000" + "0300070101000000" +
		"00000000000000004000000000000000" + "0000000000000000" + "03000000")
	if v, err := programVersion(header); err != nil || v != 3 {
		t.Error(v, err)
	}
	header[48] = 0
	if v, err := programVersion(header); err != nil || v != 0 {
		t.Error(v, err)
	}
	for _, bad := range [][]byte{nil, []byte("\x7fELF"), append([]byte("no"), header...)} {
		if _, err := programVersion(bad); err == nil {
			t.Errorf("%q is a program", bad)
		}
	}
}
