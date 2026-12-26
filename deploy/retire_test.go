package main

import (
	"encoding/binary"
	"errors"
	"strings"
	"testing"

	"github.com/gagliardetto/solana-go"
)

// oldOne is a paused deployment with this much in its vaults, in base units.
func oldOne(t *testing.T, tiny, ram uint64) launch {
	t.Helper()
	l := newLaunch(t)
	if err := l.initialize(); err != nil {
		t.Fatal(err)
	}
	binary.LittleEndian.PutUint64(l.fake.accounts[l.p.vault()].data[64:], tiny)
	binary.LittleEndian.PutUint64(l.fake.accounts[l.p.ramVault()].data[64:], ram)
	return l
}

func (l launch) retire(lose string) error {
	return retire(ctx, l.chain, l.p.program, solana.PublicKey{42}, lose)
}

func (l launch) closed() bool {
	code, _ := codeAddress(l.p.program)
	return l.fake.accounts[code] == nil
}

func TestAnEmptyDeploymentCanBeClosed(t *testing.T) {
	l := oldOne(t, 0, 0)
	l.sending = false
	if err := l.retire(""); !errors.Is(err, errDryRun) || l.closed() {
		t.Fatalf("a dry run: %v", err)
	}
	l.sending = true
	if err := l.retire(""); err != nil || !l.closed() {
		t.Fatal(err)
	}
	if err := l.retire(""); err != nil {
		t.Errorf("a second time: %v", err)
	}
}

// Closing makes what is inside unreachable for good.
func TestADeploymentWithTokensStaysUnlessTheLossIsNamed(t *testing.T) {
	const loss = "12.345678 TINY and 0.010000 RAM"
	for _, lose := range []string{"", "yes", "12.345678 TINY", "12.345677 TINY and 0.010000 RAM", "0.000000 TINY and 0.000000 RAM", loss + "."} {
		l := oldOne(t, 12_345_678, 10_000)
		sent := len(l.fake.sent)
		err := l.retire(lose)
		if err == nil || len(l.fake.sent) != sent || l.closed() {
			t.Fatalf("%q closed it: %v", lose, err)
		}
		if !strings.Contains(err.Error(), loss) {
			t.Errorf("%q: it doesn't say what is lost: %v", lose, err)
		}
	}
	l := oldOne(t, 12_345_678, 10_000)
	if err := l.retire(loss); err != nil || !l.closed() {
		t.Error(err)
	}
	// Only one kind left is a loss too.
	for _, l := range []launch{oldOne(t, 1, 0), oldOne(t, 0, 1)} {
		if err := l.retire(""); err == nil || l.closed() {
			t.Errorf("it closed: %v", err)
		}
	}
}

func TestWhatIsNeverClosed(t *testing.T) {
	for name, change := range map[string]func(l *launch){
		"it is open": func(l *launch) { l.fake.accounts[l.p.config()].data[105] = 0 },
		"another key can upgrade it": func(l *launch) {
			code, _ := codeAddress(l.p.program)
			l.fake.accounts[code].data[13]++
		},
		"an unknown config": func(l *launch) { l.fake.accounts[l.p.config()].data[0]++ },
		"an unknown vault":  func(l *launch) { l.fake.accounts[l.p.vault()].owner = solana.PublicKey{3} },
		"no vault":          func(l *launch) { delete(l.fake.accounts, l.p.ramVault()) },
		"not a program":     func(l *launch) { l.p.program = solana.PublicKey{5} },
	} {
		l := oldOne(t, 0, 0)
		change(&l)
		sent := len(l.fake.sent)
		if err := l.retire(""); err == nil || len(l.fake.sent) != sent {
			t.Errorf("%s: %v", name, err)
		}
	}
	l := oldOne(t, 0, 0)
	if err := retire(ctx, l.chain, l.p.program, l.p.program, ""); err == nil || l.closed() {
		t.Errorf("it closed the current program: %v", err)
	}
}

func TestTheReportCountsTheLocks(t *testing.T) {
	c, fake, out := testChain(t)
	l := oldOne(t, 5, 0)
	fake.accounts = l.fake.accounts
	c.key = l.key
	for i := range 3 {
		data := append(discriminator("account:Lock"), byte(i))
		fake.accounts[solana.PublicKey{100, byte(i)}] = &fakeAccount{1, l.p.program, data}
	}
	if err := retire(ctx, c, l.p.program, solana.PublicKey{42}, ""); err == nil {
		t.Error("it isn't empty")
	}
	for _, want := range []string{"3 locks", "0 positions", "0.000005 TINY"} {
		if !strings.Contains(out.String(), want) {
			t.Errorf("the report lacks %q:\n%s", want, out)
		}
	}
}
