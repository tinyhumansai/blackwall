package main

import (
	"bytes"
	"crypto/rand"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"testing"

	"github.com/gagliardetto/solana-go"
)

// metadataProgram does what the real one does with the instructions the tool sends.
func metadataProgram(t *testing.T, l launch) *fakeAccount {
	address := idlAddress(l.p.program)
	kept := l.fake.account(address)
	l.fake.others = func(program solana.PublicKey, a solana.AccountMetaSlice, data []byte) {
		if program != metadata {
			return
		}
		if a[0].PublicKey != address || a[1].PublicKey != l.key.PublicKey() || !a[1].IsSigner {
			t.Errorf("accounts %v", a)
		}
		switch data[0] {
		case 7:
			if len(kept.data) != 0 || kept.lamports == 0 {
				t.Error("allocated twice, or without rent")
			}
			kept.owner, kept.data = metadata, make([]byte, 96)
			kept.data[0] = 1
			copy(kept.data[1:], l.p.program[:])
			copy(kept.data[33:], a[1].PublicKey[:])
			kept.data[66] = 1
			copy(kept.data[67:], data[1:17])
		case 0:
			at := 96 + int(binary.LittleEndian.Uint32(data[1:]))
			if a[2].PublicKey != metadata || kept.data[0] != 1 {
				t.Error("a write to something else than a buffer")
			}
			for len(kept.data) < at+len(data)-5 {
				kept.data = append(kept.data, 0)
			}
			copy(kept.data[at:], data[5:])
		case 1:
			if len(data) != 21 || kept.data[0] != 1 {
				t.Errorf("initialized with %d bytes", len(data))
			}
			kept.data[0] = 2
			clear(kept.data[33:65])
			copy(kept.data[83:], data[17:21])
			binary.LittleEndian.PutUint32(kept.data[87:], uint32(len(kept.data)-96))
		default:
			t.Errorf("instruction %d", data[0])
		}
		if kept.lamports < rent(uint64(len(kept.data))) {
			t.Error("too little rent")
		}
	}
	return kept
}

// interfaceFile is one that needs several transactions, also when it is compressed.
func interfaceFile() []byte {
	noise := make([]byte, 2000)
	_, _ = rand.Read(noise)
	return []byte(`{"address":"` + hex.EncodeToString(noise) + `"}`)
}

func TestTheInterfaceIsPublishedOnce(t *testing.T) {
	l, file := newLaunch(t), interfaceFile()
	kept := metadataProgram(t, l)
	if err := publishIDL(ctx, l.chain, l.p.program, file); err != nil {
		t.Fatal(err)
	}
	got, err := readIDL(kept.data)
	if err != nil || !bytes.Equal(got, file) {
		t.Fatalf("read back %d bytes: %v", len(got), err)
	}
	if want := []byte{1, 2, 1, 0}; !bytes.Equal(kept.data[83:87], want) {
		t.Errorf("utf-8, zlib, JSON, here: got %v", kept.data[83:87])
	}
	sent := len(l.fake.sent)
	if err := publishIDL(ctx, l.chain, l.p.program, file); err != nil || len(l.fake.sent) != sent {
		t.Errorf("a second time: %v", err)
	}
	if err := publishIDL(ctx, l.chain, l.p.program, interfaceFile()); err == nil || len(l.fake.sent) != sent {
		t.Errorf("another interface is there: %v", err)
	}
}

func TestPublishingGoesOnAfterItStopped(t *testing.T) {
	file := interfaceFile()
	for stop := 1; stop <= 5; stop++ {
		l := newLaunch(t)
		kept, before := metadataProgram(t, l), len(l.fake.sent)
		l.fake.answer = func(n int) int {
			if n > before+stop {
				return 403
			}
			return 0
		}
		if err := publishIDL(ctx, l.chain, l.p.program, file); stop < 5 && !errors.Is(err, errRefused) {
			t.Fatalf("after %d: %v", stop, err)
		}
		l.fake.answer = nil
		client, _ := newClient(l.fake.address, pace{tries: 1})
		l.rpc = client
		if err := publishIDL(ctx, l.chain, l.p.program, file); err != nil {
			t.Fatalf("after %d: %v", stop, err)
		}
		if got, err := readIDL(kept.data); err != nil || !bytes.Equal(got, file) {
			t.Errorf("after %d: %v", stop, err)
		}
	}
}

func TestADryRunOfPublishingSendsNothing(t *testing.T) {
	l := newLaunch(t)
	metadataProgram(t, l)
	l.sending = false
	sent := len(l.fake.sent)
	if err := publishIDL(ctx, l.chain, l.p.program, interfaceFile()); !errors.Is(err, errDryRun) || len(l.fake.sent) != sent {
		t.Error(err)
	}
}

func TestBrokenInterfacesAreErrors(t *testing.T) {
	for _, data := range [][]byte{nil, make([]byte, 96), append(append([]byte{2}, make([]byte, 95)...), 1, 2, 3)} {
		if _, err := readIDL(data); err == nil {
			t.Errorf("read %d bytes", len(data))
		}
	}
}
