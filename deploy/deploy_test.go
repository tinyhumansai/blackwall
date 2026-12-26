package main

import (
	"bytes"
	"errors"
	"testing"

	"github.com/gagliardetto/solana-go"
)

func deployed(t *testing.T, file []byte) (*chain, *fakeChain, solana.PrivateKey) {
	t.Helper()
	c, fake, _ := testChain(t)
	program, _ := solana.NewRandomPrivateKey()
	if _, err := testUpload(c).run(ctx, file); err != nil {
		t.Fatal(err)
	}
	if err := deployProgram(ctx, c, program, file); err != nil {
		t.Fatal(err)
	}
	return c, fake, program
}

func TestItDeploysAndComparesTheBytes(t *testing.T) {
	file := testFile(3000)
	c, fake, program := deployed(t, file)
	code, _ := codeAddress(program.PublicKey())
	if !bytes.Equal(fake.accounts[code].data[codeHeader:], file) {
		t.Error("the code differs")
	}
	sent := len(fake.sent)
	if err := deployProgram(ctx, c, program, file); err != nil || len(fake.sent) != sent {
		t.Errorf("a second time: %v, %d more sent", err, len(fake.sent)-sent)
	}
}

func TestAProgramAddressWithSOLOnItStillWorks(t *testing.T) {
	c, fake, _ := testChain(t)
	program, _ := solana.NewRandomPrivateKey()
	fake.account(program.PublicKey()).lamports = 3
	file := testFile(50)
	if _, err := testUpload(c).run(ctx, file); err != nil {
		t.Fatal(err)
	}
	if err := deployProgram(ctx, c, program, file); err != nil {
		t.Fatal(err)
	}
	if got := fake.accounts[program.PublicKey()]; got.owner != loader || got.lamports != rent(36) {
		t.Errorf("the program account is %+v", got)
	}
}

func TestADifferentProgramThereIsAnError(t *testing.T) {
	file := testFile(3000)
	for name, change := range map[string]func(code *fakeAccount){
		"a byte":            func(a *fakeAccount) { a.data[codeHeader+7]++ },
		"longer":            func(a *fakeAccount) { a.data = append(a.data, 1) },
		"shorter":           func(a *fakeAccount) { a.data = a.data[:len(a.data)-1] },
		"another authority": func(a *fakeAccount) { a.data[13]++ },
		"no authority":      func(a *fakeAccount) { a.data[12] = 0 },
	} {
		c, fake, program := deployed(t, file)
		code, _ := codeAddress(program.PublicKey())
		change(fake.accounts[code])
		sent := len(fake.sent)
		if err := deployProgram(ctx, c, program, file); err == nil || len(fake.sent) != sent {
			t.Errorf("%s: %v", name, err)
		}
	}
}

func TestRoomToGrowIsNotADifference(t *testing.T) {
	file := testFile(100)
	c, fake, program := deployed(t, file)
	code, _ := codeAddress(program.PublicKey())
	fake.accounts[code].data = append(fake.accounts[code].data, make([]byte, 64)...)
	if err := deployProgram(ctx, c, program, file); err != nil {
		t.Error(err)
	}
}

// Closing is final: the loader never lets the address be used again.
func TestAClosedAddressIsAnError(t *testing.T) {
	file := testFile(100)
	c, fake, program := deployed(t, file)
	code, _ := codeAddress(program.PublicKey())
	delete(fake.accounts, code)
	if err := deployProgram(ctx, c, program, file); !errors.Is(err, errClosed) {
		t.Error(err)
	}
}

func TestAnIncompleteBufferIsNotDeployed(t *testing.T) {
	c, fake, _ := testChain(t)
	program, _ := solana.NewRandomPrivateKey()
	file := testFile(2000)
	buffer, err := testUpload(c).run(ctx, file)
	if err != nil {
		t.Fatal(err)
	}
	fake.accounts[buffer].data[bufferHeader+1999]++
	sent := len(fake.sent)
	if err := deployProgram(ctx, c, program, file); err == nil || len(fake.sent) != sent {
		t.Error(err)
	}
}

// A program can't be called in the slot it was deployed in.
func TestDeployingEndsWhenTheProgramCanBeCalled(t *testing.T) {
	_, fake, _ := deployed(t, testFile(3000))
	if fake.slot < 9 {
		t.Errorf("it went on in slot %d", fake.slot)
	}
}
