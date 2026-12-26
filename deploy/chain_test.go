package main

import (
	"bytes"
	"context"
	"errors"
	"strings"
	"testing"
	"time"

	"github.com/gagliardetto/solana-go"
	"github.com/gagliardetto/solana-go/programs/system"
)

var ctx = context.Background()

// testChain is a chain that may send, with an authority that has 100 SOL.
func testChain(t *testing.T) (*chain, *fakeChain, *bytes.Buffer) {
	t.Helper()
	fake, endpoint := newFake(t)
	client, _ := newClient(endpoint, pace{gap: 0, wait: time.Millisecond, tries: 3})
	key, _ := solana.NewRandomPrivateKey()
	fake.account(key.PublicKey()).lamports = 100 * solana.LAMPORTS_PER_SOL
	var out bytes.Buffer
	c := &chain{rpc: client, key: key, price: 1000, sending: true, out: &out, poll: time.Millisecond}
	return c, fake, &out
}

func pay(c *chain, to solana.PublicKey) solana.Instruction {
	return system.NewTransferInstruction(5, c.key.PublicKey(), to).Build()
}

func TestADryRunSendsNothing(t *testing.T) {
	c, fake, out := testChain(t)
	c.sending = false
	c.confirm = func() error { t.Error("asked for the address"); return nil }
	err := c.do(ctx, "a payment", 10_000, []solana.Instruction{pay(c, solana.PublicKey{9})})
	if !errors.Is(err, errDryRun) {
		t.Fatal(err)
	}
	if len(fake.sent) != 0 {
		t.Error("it sent something")
	}
	if !strings.Contains(out.String(), "a payment") {
		t.Errorf("said %q", out)
	}
}

func TestNothingIsSentWithoutTheTypedAddress(t *testing.T) {
	c, fake, _ := testChain(t)
	no := errors.New("typed something else")
	c.confirm = func() error { return no }
	if err := c.do(ctx, "a payment", 10_000, []solana.Instruction{pay(c, solana.PublicKey{9})}); !errors.Is(err, no) {
		t.Fatal(err)
	}
	if len(fake.sent) != 0 {
		t.Error("it sent something")
	}
}

func TestItAsksForTheAddressOnce(t *testing.T) {
	c, fake, _ := testChain(t)
	asked := 0
	c.confirm = func() error { asked++; return nil }
	for units := range uint32(3) {
		if err := c.do(ctx, "a payment", 10_000+units, []solana.Instruction{pay(c, solana.PublicKey{9})}); err != nil {
			t.Fatal(err)
		}
	}
	if asked != 1 || fake.accounts[solana.PublicKey{9}].lamports != 15 {
		t.Errorf("asked %d times, paid %d", asked, fake.accounts[solana.PublicKey{9}].lamports)
	}
}

func TestWhatFailsInTheSimulationIsNotSent(t *testing.T) {
	c, fake, _ := testChain(t)
	fake.fails = "AlreadyPaused"
	err := c.do(ctx, "a payment", 10_000, []solana.Instruction{pay(c, solana.PublicKey{9})})
	if err == nil || !strings.Contains(err.Error(), "AlreadyPaused") {
		t.Fatal(err)
	}
	if len(fake.sent) != 0 {
		t.Error("it sent something")
	}
}

// Signing again before the first one has expired could do a thing twice.
func TestALostTransactionIsSentAgainAsItWas(t *testing.T) {
	c, fake, _ := testChain(t)
	c.resend = time.Millisecond
	fake.answer = func(n int) int {
		if n < 3 {
			return -1
		}
		return 0
	}
	if err := c.do(ctx, "a payment", 10_000, []solana.Instruction{pay(c, solana.PublicKey{9})}); err != nil {
		t.Fatal(err)
	}
	for _, tx := range fake.sent {
		if tx.Signatures[0] != fake.sent[0].Signatures[0] {
			t.Error("signed twice")
		}
	}
	if len(fake.sent) < 3 || fake.accounts[solana.PublicKey{9}].lamports != 5 {
		t.Errorf("%d sent, %d paid", len(fake.sent), fake.accounts[solana.PublicKey{9}].lamports)
	}
}

func TestAnExpiredTransactionIsAnError(t *testing.T) {
	c, fake, _ := testChain(t)
	c.resend = time.Millisecond
	fake.expired = true
	err := c.do(ctx, "a payment", 10_000, []solana.Instruction{pay(c, solana.PublicKey{9})})
	if !errors.Is(err, errExpired) {
		t.Fatal(err)
	}
}

// If the tool dies while it waits, the signature is the only way to look it up.
func TestTheSignatureIsWrittenDownBeforeSending(t *testing.T) {
	c, fake, _ := testChain(t)
	var noted []string
	c.note = func(what string, s solana.Signature) error {
		if len(fake.sent) != 0 {
			t.Error("already sent")
		}
		noted = append(noted, what+" "+s.String())
		return nil
	}
	if err := c.do(ctx, "a payment", 10_000, []solana.Instruction{pay(c, solana.PublicKey{9})}); err != nil {
		t.Fatal(err)
	}
	if len(noted) != 1 || noted[0] != "a payment "+fake.sent[0].Signatures[0].String() {
		t.Error(noted)
	}
}
