package main

import (
	"bytes"
	"errors"
	"math/rand/v2"
	"strings"
	"testing"
	"time"

	"github.com/gagliardetto/solana-go"
)

// program is a made-up program file.
func testFile(size int) []byte {
	r := rand.New(rand.NewPCG(1, 2))
	file := make([]byte, size)
	for i := range file {
		file[i] = byte(r.Uint32() | 1)
	}
	return file
}

func testUpload(c *chain) upload {
	return upload{chain: c, between: time.Millisecond, onError: time.Millisecond}
}

func TestItUploadsTheFile(t *testing.T) {
	for _, size := range []int{1, chunk, chunk + 1, 5*chunk - 1} {
		c, fake, _ := testChain(t)
		file := testFile(size)
		buffer, err := testUpload(c).run(ctx, file)
		if err != nil {
			t.Fatal(err)
		}
		if got := fake.accounts[buffer].data[bufferHeader:]; !bytes.Equal(got, file) {
			t.Errorf("%d bytes: the buffer differs", size)
		}
		if fake.accounts[buffer].lamports != rent(uint64(bufferHeader+size)) {
			t.Error("wrong rent")
		}
	}
}

func TestLostPartsAreSentAgain(t *testing.T) {
	c, fake, _ := testChain(t)
	file := testFile(20 * chunk)
	fake.answer = func(n int) int {
		if n > 1 && n%3 == 0 {
			return -1
		}
		return 0
	}
	buffer, err := testUpload(c).run(ctx, file)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(fake.accounts[buffer].data[bufferHeader:], file) {
		t.Error("the buffer differs")
	}
}

func TestItGoesOnWhereItStopped(t *testing.T) {
	c, fake, _ := testChain(t)
	file := testFile(20 * chunk)
	fake.answer = func(n int) int {
		if n > 11 {
			return 403
		}
		return 0
	}
	if _, err := testUpload(c).run(ctx, file); !errors.Is(err, errRefused) {
		t.Fatal(err)
	}
	if len(fake.sent) != 11 {
		t.Fatalf("%d sent", len(fake.sent))
	}
	// Another run, with another client but the same key and file.
	fake.answer = nil
	fresh, _ := newClient(fake.address, quick)
	c.rpc = fresh
	buffer, err := testUpload(c).run(ctx, file)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(fake.accounts[buffer].data[bufferHeader:], file) {
		t.Error("the buffer differs")
	}
	// The buffer and 10 parts came before, 10 parts now.
	if len(fake.sent) != 21 {
		t.Errorf("%d sent in all", len(fake.sent))
	}
	if _, err := testUpload(c).run(ctx, file); err != nil || len(fake.sent) != 21 {
		t.Error("a complete buffer is written again", err)
	}
}

func TestItStopsWhenNothingGetsThrough(t *testing.T) {
	c, fake, _ := testChain(t)
	fake.answer = func(n int) int {
		if n > 1 {
			return -1
		}
		return 0
	}
	if _, err := testUpload(c).run(ctx, testFile(3*chunk)); err == nil || !strings.Contains(err.Error(), "no progress") {
		t.Fatal(err)
	}
	if len(fake.sent) > 1+3*maxIdle {
		t.Errorf("%d sent", len(fake.sent))
	}
}

// Anyone can send a lamport to an address they can work out. That must not stop us.
func TestAnAddressWithSOLOnItStillWorks(t *testing.T) {
	c, fake, _ := testChain(t)
	file := testFile(10)
	buffer, _ := bufferAddress(c.key.PublicKey(), file)
	fake.account(buffer).lamports = 1
	if _, err := testUpload(c).run(ctx, file); err != nil {
		t.Fatal(err)
	}
	if fake.accounts[buffer].lamports != rent(uint64(bufferHeader+10)) {
		t.Error("wrong rent")
	}
}

func TestSomeoneElsesBufferIsRefused(t *testing.T) {
	file := testFile(10)
	for name, change := range map[string]func(*fakeAccount){
		"authority": func(a *fakeAccount) { a.data[5]++ },
		"owner":     func(a *fakeAccount) { a.owner = solana.TokenProgramID },
		"length":    func(a *fakeAccount) { a.data = a.data[:len(a.data)-1] },
		"state":     func(a *fakeAccount) { a.data[0] = 3 },
	} {
		c, fake, _ := testChain(t)
		buffer, err := testUpload(c).run(ctx, file)
		if err != nil {
			t.Fatal(err)
		}
		before := len(fake.sent)
		change(fake.accounts[buffer])
		if _, err := testUpload(c).run(ctx, file); err == nil || len(fake.sent) != before {
			t.Errorf("%s: %v", name, err)
		}
	}
}

func TestADryUploadSendsNothing(t *testing.T) {
	c, fake, _ := testChain(t)
	c.sending = false
	if _, err := testUpload(c).run(ctx, testFile(5000)); !errors.Is(err, errDryRun) {
		t.Fatal(err)
	}
	if len(fake.sent) != 0 {
		t.Error("it sent something")
	}
}
