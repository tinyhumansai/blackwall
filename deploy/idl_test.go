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

// metadata does what the program that keeps interfaces does with the instructions the tool sends.
func (l launch) metadata(a solana.AccountMetaSlice, data []byte) {
	t, kept := l.fake.t, l.fake.account(a[0].PublicKey)
	first, next := idlAddress(l.p.program), nextIDLAddress(l.p.program)
	if a[0].PublicKey != first && a[0].PublicKey != next || a[1].PublicKey != l.key.PublicKey() || !a[1].IsSigner {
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
		if len(data) != 21 || kept.data[0] != 1 || a[0].PublicKey != first {
			t.Errorf("initialized with %d bytes", len(data))
		}
		kept.data[0] = 2
		clear(kept.data[33:65])
		copy(kept.data[83:], data[17:21])
		binary.LittleEndian.PutUint32(kept.data[87:], uint32(len(kept.data)-96))
	case 3:
		from := l.fake.accounts[a[2].PublicKey]
		if len(data) != 5 || kept.data[0] != 2 || a[2].PublicKey != next || from.data[0] != 1 || a[3].PublicKey != l.p.program {
			t.Errorf("replaced with %v", a)
		}
		copy(kept.data[83:], data[1:5])
		kept.data = append(kept.data[:96:96], from.data[96:]...)
		binary.LittleEndian.PutUint32(kept.data[87:], uint32(len(kept.data)-96))
	case 6:
		if a[0].PublicKey == first && kept.data[0] == 2 || a[4].PublicKey != l.key.PublicKey() {
			t.Errorf("closed with %v", a)
		}
		l.fake.account(a[4].PublicKey).lamports += kept.lamports
		delete(l.fake.accounts, a[0].PublicKey)
		return
	default:
		t.Errorf("instruction %d", data[0])
	}
	if kept.lamports < rent(uint64(len(kept.data))) {
		t.Error("too little rent")
	}
}

// interfaceFile is one that needs several transactions, also when it is compressed.
func interfaceFile() []byte {
	noise := make([]byte, 2000)
	_, _ = rand.Read(noise)
	return []byte(`{"address":"` + hex.EncodeToString(noise) + `"}`)
}

func TestTheInterfaceIsPublishedOnce(t *testing.T) {
	l, file := newLaunch(t), interfaceFile()
	kept := l.fake.account(idlAddress(l.p.program))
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
}

func TestAnotherInterfaceReplacesTheOldOne(t *testing.T) {
	old, file := interfaceFile(), append(interfaceFile(), interfaceFile()...)
	for _, files := range [][2][]byte{{old, file}, {file, old}} {
		// 0 is all in one go. The others stop after that many transactions.
		for stop := range 9 {
			l := newLaunch(t)
			if err := publishIDL(ctx, l.chain, l.p.program, files[0]); err != nil {
				t.Fatal(err)
			}
			kept, before := l.fake.account(idlAddress(l.p.program)), len(l.fake.sent)
			if stop > 0 {
				l.fake.answer = func(n int) int {
					if n > before+stop {
						return 403
					}
					return 0
				}
				_ = publishIDL(ctx, l.chain, l.p.program, files[1])
				// Until the last moment explorers read an interface that is whole.
				got, err := readIDL(kept.data)
				if err != nil || !bytes.Equal(got, files[0]) && !bytes.Equal(got, files[1]) {
					t.Fatalf("after %d: a broken interface: %v", stop, err)
				}
				l.fake.answer = nil
				l.rpc, _ = newClient(l.fake.address, pace{tries: 1})
			}
			if err := publishIDL(ctx, l.chain, l.p.program, files[1]); err != nil {
				t.Fatalf("after %d: %v", stop, err)
			}
			if got, err := readIDL(kept.data); err != nil || !bytes.Equal(got, files[1]) {
				t.Errorf("after %d: %v", stop, err)
			}
			if l.fake.accounts[nextIDLAddress(l.p.program)] != nil {
				t.Errorf("after %d: the buffer keeps its SOL", stop)
			}
		}
	}
}

// An earlier run can have left the start of an interface that nobody wants any more.
func TestTheStartOfAnotherInterfaceIsThrownAway(t *testing.T) {
	l, short := newLaunch(t), interfaceFile()
	if err := publishIDL(ctx, l.chain, l.p.program, interfaceFile()); err != nil {
		t.Fatal(err)
	}
	before := len(l.fake.sent)
	l.fake.answer = func(n int) int {
		if n > before+5 {
			return 403
		}
		return 0
	}
	if err := publishIDL(ctx, l.chain, l.p.program, append(append(interfaceFile(), interfaceFile()...), interfaceFile()...)); !errors.Is(err, errRefused) {
		t.Fatal(err)
	}
	l.fake.answer = nil
	l.rpc, _ = newClient(l.fake.address, pace{tries: 1})
	if err := publishIDL(ctx, l.chain, l.p.program, short); err != nil {
		t.Fatal(err)
	}
	if got, err := readIDL(l.fake.accounts[idlAddress(l.p.program)].data); err != nil || !bytes.Equal(got, short) {
		t.Error(err)
	}
}

func TestPublishingGoesOnAfterItStopped(t *testing.T) {
	file := interfaceFile()
	for stop := 1; stop <= 5; stop++ {
		l := newLaunch(t)
		kept, before := l.fake.account(idlAddress(l.p.program)), len(l.fake.sent)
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
