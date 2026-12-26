package main

import (
	"bytes"
	"encoding/binary"
	"encoding/json"
	"errors"
	"os"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/gagliardetto/solana-go"
)

// configData is a config account as the program writes it.
func configData(s settings) []byte {
	data := []byte{155, 12, 170, 224, 30, 250, 204, 130}
	data = append(data, s.authority[:]...)
	if s.next == nil {
		data = append(data, 0)
	} else {
		data = append(append(data, 1), s.next[:]...)
	}
	data = append(data, s.tiny[:]...)
	data = binary.LittleEndian.AppendUint64(data, uint64(s.cooldown/time.Second))
	data = binary.LittleEndian.AppendUint64(data, s.staked)
	data = binary.LittleEndian.AppendUint64(data, s.target)
	data = binary.LittleEndian.AppendUint64(data, 1_800_000_000)
	paused := byte(0)
	if s.paused {
		paused = 1
	}
	data = append(data, paused, 254, 253)
	return append(data, make([]byte, configSize-len(data))...)
}

// mintData is a Token-2022 mint without a freeze authority, with a link in its metadata.
func mintData(authority *solana.PublicKey, supply uint64, decimals byte, uri string) []byte {
	data := make([]byte, 82)
	if authority != nil {
		data[0] = 1
		copy(data[4:], authority[:])
	}
	binary.LittleEndian.PutUint64(data[36:], supply)
	data[44], data[45] = decimals, 1
	data = append(data, make([]byte, 83)...)
	return append(append(data, 1), uri...)
}

func TestTheConfigIsReadAsTheProgramWritesIt(t *testing.T) {
	next := solana.PublicKey{5}
	for _, want := range []settings{
		{authority: solana.PublicKey{1}, tiny: tinyMint, cooldown: 168 * time.Hour, staked: 3, target: 100_000_000, paused: true},
		{authority: solana.PublicKey{1}, next: &next, tiny: tinyMint, cooldown: time.Hour, target: 7},
	} {
		got, err := parseSettings(configData(want))
		if err != nil {
			t.Fatal(err)
		}
		if (got.next == nil) != (want.next == nil) || got.next != nil && *got.next != *want.next {
			t.Errorf("next is %v", got.next)
		}
		got.next, want.next = nil, nil
		if got != want {
			t.Errorf("got %+v, want %+v", got, want)
		}
	}
	good := configData(settings{})
	for name, data := range map[string][]byte{
		"short": good[:139], "long": append(slices.Clone(good), 0), "empty": nil,
		"another account": append([]byte{1}, good[1:]...),
		"a bad option":    append(append(slices.Clone(good[:40]), 2), good[41:]...),
	} {
		if _, err := parseSettings(data); err == nil {
			t.Errorf("%s: no error", name)
		}
	}
}

// The interface that CI compares with the program decides what the instructions look like.
func TestTheInstructionsMatchTheInterface(t *testing.T) {
	raw, err := os.ReadFile("../idl/staking.json")
	if err != nil {
		t.Fatal(err)
	}
	var idl struct {
		Instructions []struct {
			Name          string
			Discriminator []byte
			Accounts      []struct {
				Name             string
				Writable, Signer bool
			}
		}
	}
	// JSON numbers don't decode into bytes.
	if err := json.Unmarshal(bytesAsText(raw), &idl); err != nil {
		t.Fatal(err)
	}
	p := testProject(t)
	key := solana.PublicKey{1}
	ours := map[string]solana.Instruction{"initialize": p.initialize(key), "set_paused": p.setPaused(key, true)}
	for _, want := range idl.Instructions {
		ix := ours[want.Name]
		if ix == nil {
			continue
		}
		delete(ours, want.Name)
		data, _ := ix.Data()
		if !bytes.Equal(data[:8], want.Discriminator) {
			t.Errorf("%s starts with %v", want.Name, data[:8])
		}
		if len(ix.Accounts()) != len(want.Accounts) {
			t.Fatalf("%s has %d accounts", want.Name, len(ix.Accounts()))
		}
		for i, a := range ix.Accounts() {
			if a.IsWritable != want.Accounts[i].Writable || a.IsSigner != want.Accounts[i].Signer {
				t.Errorf("%s: %s is %+v", want.Name, want.Accounts[i].Name, a)
			}
		}
	}
	if len(ours) != 0 {
		t.Errorf("not in the interface: %v", ours)
	}
}

// bytesAsText turns the discriminators into what JSON has for bytes.
func bytesAsText(raw []byte) []byte {
	var v any
	_ = json.Unmarshal(raw, &v)
	for _, i := range v.(map[string]any)["instructions"].([]any) {
		m := i.(map[string]any)
		var b []byte
		for _, n := range m["discriminator"].([]any) {
			b = append(b, byte(n.(float64)))
		}
		m["discriminator"] = b
	}
	out, _ := json.Marshal(v)
	return out
}

func testProject(t *testing.T) project {
	t.Helper()
	p, err := readProject(folder(t, source()))
	if err != nil {
		t.Fatal(err)
	}
	return p
}

// launch is a deployed program on a chain that can do its instructions, with a ready site.
type launch struct {
	*chain
	fake *fakeChain
	p    project
	file []byte
	site site
	// answers is what the site serves.
	answers map[string]*answer
}

func newLaunch(t *testing.T) launch {
	t.Helper()
	file := testFile(3000)
	c, fake, program := deployed(t, file)
	l := launch{chain: c, fake: fake, file: file}
	l.site = siteWith(t, func(f map[string]*answer) { l.answers = f })
	l.p = l.site.project
	l.p.program, l.p.ramSeed = program.PublicKey(), testSeed
	l.p.ramMint = l.p.must(testSeed)
	l.site.project = l.p
	l.serve(t)
	l.programs()
	return l
}

// serve puts the program's addresses on the site.
func (l launch) serve(t *testing.T) {
	t.Helper()
	l.answers["/llms.txt"] = &answer{200, "text/plain", "", l.p.program.String() + l.p.ramMint.String()}
	owner := solana.PublicKey{1}
	tx, err := solana.NewTransaction([]solana.Instruction{solana.NewInstruction(l.p.program,
		solana.AccountMetaSlice{solana.Meta(owner).SIGNER(), solana.Meta(l.p.ramMint)}, nil)}, solana.Hash{}, solana.TransactionPayer(owner))
	if err != nil {
		t.Fatal(err)
	}
	l.answers["/api/withdraw"] = &answer{200, "application/json", "", `{"transaction":"` + tx.MustToBase64() + `"}`}
}

// programs lets the chain do the instructions of our program, the interfaces' and the records'.
func (l launch) programs() {
	config, fake := l.p.config(), l.fake
	fake.others = func(program solana.PublicKey, a solana.AccountMetaSlice, data []byte) {
		switch program {
		case metadata:
			l.metadata(a, data)
			return
		case verifier:
			l.recorded(a, data)
			return
		case l.p.program:
		default:
			return
		}
		switch data[0] {
		case 175:
			put := func(key, owner solana.PublicKey, data []byte) {
				fake.accounts[key] = &fakeAccount{rent(uint64(len(data))), owner, data}
			}
			put(config, program, configData(settings{
				authority: a[0].PublicKey, tiny: a[2].PublicKey,
				cooldown: time.Duration(binary.LittleEndian.Uint64(data[8:])) * time.Second,
				target:   binary.LittleEndian.Uint64(data[16:]),
			}))
			put(l.p.ramMint, solana.Token2022ProgramID, mintData(&config, 0, 6, l.p.ramURI))
			put(l.p.collection(), solana.Token2022ProgramID, mintData(nil, 0, 0, l.p.locksURI))
			put(l.p.vault(), solana.Token2022ProgramID, tokenData(tinyMint, config, 0))
			put(l.p.ramVault(), solana.Token2022ProgramID, tokenData(l.p.ramMint, config, 0))
		case 91:
			fake.accounts[config].data[137-32] = data[8]
		}
	}
}

func tokenData(mint, owner solana.PublicKey, amount uint64) []byte {
	data := append(slices.Clone(mint[:]), owner[:]...)
	data = binary.LittleEndian.AppendUint64(data, amount)
	data = append(data, make([]byte, 165-len(data))...)
	data[108] = 1
	return data
}

func (l launch) initialize() error { return initialize(ctx, l.chain, l.p, l.file, l.site) }
func (l launch) open() error       { return open(ctx, l.chain, l.p, l.file, l.site) }

func (l launch) paused(t *testing.T) bool {
	t.Helper()
	s, err := parseSettings(l.fake.accounts[l.p.config()].data)
	if err != nil {
		t.Fatal(err)
	}
	return s.paused
}

func TestInitializePausesInTheSameTransaction(t *testing.T) {
	l := newLaunch(t)
	sent := len(l.fake.sent)
	if err := l.initialize(); err != nil {
		t.Fatal(err)
	}
	if n := len(l.fake.sent) - sent; n != 1 {
		t.Errorf("%d transactions", n)
	}
	if !l.paused(t) {
		t.Error("anyone can mint")
	}
	if err := l.initialize(); err != nil || len(l.fake.sent) != sent+1 {
		t.Errorf("a second time: %v, %d sent", err, len(l.fake.sent)-sent)
	}
}

func TestTheTokenIsNotMadeBeforeTheSiteIsReady(t *testing.T) {
	l := newLaunch(t)
	sent := len(l.fake.sent)
	l.answers["/locks.json"].status = 404
	if err := l.initialize(); err == nil || len(l.fake.sent) != sent {
		t.Errorf("%v, %d sent", err, len(l.fake.sent)-sent)
	}
}

func TestOnlyOurProgramIsInitialized(t *testing.T) {
	l := newLaunch(t)
	sent := len(l.fake.sent)
	l.file = testFile(2999)
	if err := l.initialize(); err == nil || len(l.fake.sent) != sent {
		t.Errorf("%v, %d sent", err, len(l.fake.sent)-sent)
	}
	l = newLaunch(t)
	l.p.program = solana.PublicKey{4}
	if err := l.initialize(); err == nil {
		t.Error("there is no program")
	}
}

func TestOpening(t *testing.T) {
	l := newLaunch(t)
	if err := l.open(); err == nil {
		t.Error("it wasn't initialized")
	}
	if err := l.initialize(); err != nil {
		t.Fatal(err)
	}
	sent := len(l.fake.sent)
	l.sending = false
	if err := l.open(); !errors.Is(err, errDryRun) || len(l.fake.sent) != sent || !l.paused(t) {
		t.Errorf("a dry run: %v", err)
	}
	l.sending = true
	if err := l.open(); err != nil || l.paused(t) {
		t.Fatalf("not open: %v", err)
	}
	sent = len(l.fake.sent)
	if err := l.open(); err != nil || len(l.fake.sent) != sent {
		t.Errorf("a second time: %v", err)
	}
}

// Each of these alone has to keep it shut.
func TestItOnlyOpensWhenEverythingIsRight(t *testing.T) {
	for name, change := range map[string]func(l *launch, s *settings){
		"target":             func(_ *launch, s *settings) { s.target++ },
		"cooldown":           func(_ *launch, s *settings) { s.cooldown = 25 * time.Hour },
		"TINY":               func(_ *launch, s *settings) { s.tiny[0]++ },
		"authority":          func(_ *launch, s *settings) { s.authority[0]++ },
		"proposed authority": func(_ *launch, s *settings) { s.next = &solana.PublicKey{3} },
		"program":            func(l *launch, _ *settings) { l.file = testFile(2999) },
		"upgrade authority": func(l *launch, _ *settings) {
			code, _ := codeAddress(l.p.program)
			l.fake.accounts[code].data[13]++
		},
		"RAM's authority":        func(l *launch, _ *settings) { l.fake.accounts[l.p.ramMint].data[4]++ },
		"RAM can be frozen":      func(l *launch, _ *settings) { l.fake.accounts[l.p.ramMint].data[46] = 1 },
		"RAM's decimals":         func(l *launch, _ *settings) { l.fake.accounts[l.p.ramMint].data[44] = 9 },
		"RAM's token program":    func(l *launch, _ *settings) { l.fake.accounts[l.p.ramMint].owner = solana.TokenProgramID },
		"RAM's link":             func(l *launch, _ *settings) { l.fake.accounts[l.p.ramMint].data[170]++ },
		"no RAM":                 func(l *launch, _ *settings) { delete(l.fake.accounts, l.p.ramMint) },
		"no collection":          func(l *launch, _ *settings) { delete(l.fake.accounts, l.p.collection()) },
		"collection's authority": func(l *launch, _ *settings) { l.fake.accounts[l.p.collection()].data[0] = 1 },
		"collection's link":      func(l *launch, _ *settings) { l.fake.accounts[l.p.collection()].data[170]++ },
		"no vault":               func(l *launch, _ *settings) { delete(l.fake.accounts, l.p.vault()) },
		"the RAM vault's mint":   func(l *launch, _ *settings) { l.fake.accounts[l.p.ramVault()].data[0]++ },
		"the vault's owner":      func(l *launch, _ *settings) { l.fake.accounts[l.p.vault()].data[32]++ },
		"the pages":              func(l *launch, _ *settings) { l.answers["/llms.txt"].body = "old" },
		"the server":             func(l *launch, _ *settings) { l.answers["/api/withdraw"].body = "{}" },
		"the picture":            func(l *launch, _ *settings) { l.answers["/ram-stick.png"].open = "" },
	} {
		l := newLaunch(t)
		if err := l.initialize(); err != nil {
			t.Fatal(err)
		}
		config := l.fake.accounts[l.p.config()]
		s, _ := parseSettings(config.data)
		change(&l, &s)
		config.data = configData(s)
		sent := len(l.fake.sent)
		if err := l.open(); err == nil || errors.Is(err, errDryRun) || len(l.fake.sent) != sent {
			t.Errorf("%s: %v, %d sent", name, err, len(l.fake.sent)-sent)
		} else if strings.TrimSpace(err.Error()) == "" {
			t.Errorf("%s: doesn't say why", name)
		}
	}
}
